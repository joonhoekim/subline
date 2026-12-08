//! 2-bul (dubeolsik) Hangul composition like libhangul's "2" keyboard with its default options.
//! Jamo are Unicode conjoining jamo (choseong U+1100.., jungseong U+1161.., jongseong U+11A8..).

/// What one key or backspace did. `commit` is final text; `preedit` replaces the composing text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// False when the key is not Hangul: the composing text was committed and the caller should
    /// insert the key itself.
    pub consumed: bool,
    pub commit: String,
    pub preedit: String,
}

#[derive(Debug, Clone, Default)]
pub struct Automaton {
    cho: u32,
    jung: u32,
    jong: u32,
    /// Every jamo pushed, in order, so backspace undoes one keystroke.
    stack: Vec<u32>,
    commit: String,
}

/// The QWERTY key of the 2-bul layout to its jamo; shift gives the doubled consonants and ㅒ ㅖ.
pub fn keymap(key: char) -> Option<u32> {
    let jamo = match key {
        'q' => 0x1107,
        'w' => 0x110c,
        'e' => 0x1103,
        'r' => 0x1100,
        't' => 0x1109,
        'y' => 0x116d,
        'u' => 0x1167,
        'i' => 0x1163,
        'o' => 0x1162,
        'p' => 0x1166,
        'a' => 0x1106,
        's' => 0x1102,
        'd' => 0x110b,
        'f' => 0x1105,
        'g' => 0x1112,
        'h' => 0x1169,
        'j' => 0x1165,
        'k' => 0x1161,
        'l' => 0x1175,
        'z' => 0x110f,
        'x' => 0x1110,
        'c' => 0x110e,
        'v' => 0x1111,
        'b' => 0x1172,
        'n' => 0x116e,
        'm' => 0x1173,
        'Q' => 0x1108,
        'W' => 0x110d,
        'E' => 0x1104,
        'R' => 0x1101,
        'T' => 0x110a,
        'O' => 0x1164,
        'P' => 0x1168,
        'A'..='Z' => return keymap(key.to_ascii_lowercase()),
        _ => return None,
    };
    Some(jamo)
}

fn is_cho(c: u32) -> bool {
    (0x1100..=0x1112).contains(&c)
}
fn is_jung(c: u32) -> bool {
    (0x1161..=0x1175).contains(&c)
}
fn is_jong(c: u32) -> bool {
    (0x11a8..=0x11c2).contains(&c)
}

const CHO_TO_JONG: [u32; 19] = [
    0x11a8, 0x11a9, 0x11ab, 0x11ae, 0, 0x11af, 0x11b7, 0x11b8, 0, 0x11ba, 0x11bb, 0x11bc, 0x11bd,
    0, 0x11be, 0x11bf, 0x11c0, 0x11c1, 0x11c2,
];

fn cho_to_jong(c: u32) -> u32 {
    if is_cho(c) {
        CHO_TO_JONG[(c - 0x1100) as usize]
    } else {
        0
    }
}

fn jong_to_cho(c: u32) -> u32 {
    CHO_TO_JONG
        .iter()
        .position(|&j| j == c && j != 0)
        .map_or(0, |i| 0x1100 + i as u32)
}

/// For a compound jongseong, the consonant that moves on to the next syllable.
fn jong_tail(c: u32) -> u32 {
    match c {
        0x11aa | 0x11b3 | 0x11b9 => 0x1109,
        0x11ac => 0x110c,
        0x11ad | 0x11b6 => 0x1112,
        0x11b0 => 0x1100,
        0x11b1 => 0x1106,
        0x11b2 => 0x1107,
        0x11b4 => 0x1110,
        0x11b5 => 0x1111,
        _ => 0,
    }
}

/// libhangul's default combination table, minus doubling by pressing a key twice.
fn combine(first: u32, second: u32) -> u32 {
    if first == second {
        return 0;
    }
    let (a, b) = if is_cho(first) && is_cho(second) {
        (cho_to_jong(first), cho_to_jong(second))
    } else {
        (first, second)
    };
    match (a, b) {
        (0x1169, 0x1161) => 0x116a,
        (0x1169, 0x1162) => 0x116b,
        (0x1169, 0x1175) => 0x116c,
        (0x116e, 0x1165) => 0x116f,
        (0x116e, 0x1166) => 0x1170,
        (0x116e, 0x1175) => 0x1171,
        (0x1173, 0x1175) => 0x1174,
        (0x11a8, 0x11ba) => 0x11aa,
        (0x11ab, 0x11bd) => 0x11ac,
        (0x11ab, 0x11c2) => 0x11ad,
        (0x11af, 0x11a8) => 0x11b0,
        (0x11af, 0x11b7) => 0x11b1,
        (0x11af, 0x11b8) => 0x11b2,
        (0x11af, 0x11ba) => 0x11b3,
        (0x11af, 0x11c0) => 0x11b4,
        (0x11af, 0x11c1) => 0x11b5,
        (0x11af, 0x11c2) => 0x11b6,
        (0x11b8, 0x11ba) => 0x11b9,
        _ => 0,
    }
}

/// Compatibility jamo (U+3131..) for a lone jamo, as composing text shows it.
fn compat(c: u32) -> char {
    const CHO: [u32; 19] = [
        0x3131, 0x3132, 0x3134, 0x3137, 0x3138, 0x3139, 0x3141, 0x3142, 0x3143, 0x3145, 0x3146,
        0x3147, 0x3148, 0x3149, 0x314a, 0x314b, 0x314c, 0x314d, 0x314e,
    ];
    const JONG: [u32; 27] = [
        0x3131, 0x3132, 0x3133, 0x3134, 0x3135, 0x3136, 0x3137, 0x3139, 0x313a, 0x313b, 0x313c,
        0x313d, 0x313e, 0x313f, 0x3140, 0x3141, 0x3142, 0x3144, 0x3145, 0x3146, 0x3147, 0x3148,
        0x314a, 0x314b, 0x314c, 0x314d, 0x314e,
    ];
    let code = if is_cho(c) {
        CHO[(c - 0x1100) as usize]
    } else if is_jung(c) {
        0x314f + (c - 0x1161)
    } else {
        JONG[(c - 0x11a8) as usize]
    };
    char::from_u32(code).unwrap()
}

/// The keys of the 2-bul layout that type `text`: a syllable or a lone jamo becomes its keys
/// (shifted ones as capitals), anything else stays. "밀리" is "alfl", and "ㅠㄱㅁㅍㄷ" is what
/// "brave" becomes when typed with Hangul on.
pub fn keys(text: &str) -> String {
    let mut keys = String::with_capacity(text.len());
    for c in text.chars() {
        match c as u32 {
            syllable @ 0xac00..=0xd7a3 => {
                let s = syllable - 0xac00;
                jamo_keys(0x1100 + s / 588, &mut keys);
                jamo_keys(0x1161 + s % 588 / 28, &mut keys);
                if s % 28 > 0 {
                    jamo_keys(0x11a7 + s % 28, &mut keys);
                }
            }
            vowel @ 0x314f..=0x3163 => jamo_keys(0x1161 + (vowel - 0x314f), &mut keys),
            0x3131..=0x314e => {
                let jamo = (0x1100..=0x1112)
                    .chain(0x11a8..=0x11c2)
                    .find(|&j| compat(j) == c);
                match jamo {
                    Some(jamo) => jamo_keys(jamo, &mut keys),
                    None => keys.push(c),
                }
            }
            _ => keys.push(c),
        }
    }
    keys
}

/// The keys of one conjoining jamo: its own, or those of the two it is combined from.
fn jamo_keys(jamo: u32, keys: &mut String) {
    let typed = if is_jong(jamo) {
        jong_to_cho(jamo)
    } else {
        jamo
    };
    if let Some(key) = ('a'..='z')
        .chain('A'..='Z')
        .find(|&key| keymap(key) == Some(typed))
    {
        keys.push(key);
        return;
    }
    let parts = if is_jong(jamo) {
        0x11a8..=0x11c2
    } else {
        0x1161..=0x1175
    };
    for first in parts.clone() {
        for second in parts.clone() {
            if combine(first, second) == jamo {
                jamo_keys(first, keys);
                jamo_keys(second, keys);
                return;
            }
        }
    }
}

impl Automaton {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    pub fn preedit(&self) -> String {
        let mut s = String::new();
        match (self.cho, self.jung, self.jong) {
            (0, 0, 0) => {}
            (cho, jung, jong) if cho != 0 && jung != 0 => {
                let j = if jong == 0 { 0 } else { jong - 0x11a7 };
                let code = 0xac00 + ((cho - 0x1100) * 21 + (jung - 0x1161)) * 28 + j;
                s.push(char::from_u32(code).unwrap());
            }
            (cho, 0, 0) => s.push(compat(cho)),
            (0, jung, 0) => s.push(compat(jung)),
            (0, 0, jong) => s.push(compat(jong)),
            (cho, jung, jong) => {
                // Not reachable from 2-bul keys; spell the parts out rather than lose them.
                s.extend(
                    [cho, jung, jong]
                        .into_iter()
                        .filter(|&c| c != 0)
                        .map(compat),
                );
            }
        }
        s
    }

    pub fn key(&mut self, key: char) -> Step {
        let consumed = match keymap(key) {
            Some(jamo) => {
                self.process(jamo);
                true
            }
            None => {
                self.commit_syllable();
                false
            }
        };
        self.step(consumed)
    }

    pub fn backspace(&mut self) -> Step {
        let Some(top) = self.stack.pop() else {
            return self.step(false);
        };
        match self.stack.last().copied() {
            None => (self.cho, self.jung, self.jong) = (0, 0, 0),
            Some(below) => {
                let keep = |kind: fn(u32) -> bool| if kind(below) { below } else { 0 };
                if is_cho(top) {
                    self.cho = keep(is_cho);
                } else if is_jung(top) {
                    self.jung = keep(is_jung);
                } else {
                    self.jong = keep(is_jong);
                }
            }
        }
        self.step(true)
    }

    pub fn flush(&mut self) -> String {
        let s = self.preedit();
        self.clear();
        s
    }

    fn step(&mut self, consumed: bool) -> Step {
        Step {
            consumed,
            commit: std::mem::take(&mut self.commit),
            preedit: self.preedit(),
        }
    }

    fn clear(&mut self) {
        (self.cho, self.jung, self.jong) = (0, 0, 0);
        self.stack.clear();
    }

    fn push(&mut self, c: u32) {
        if is_cho(c) {
            self.cho = c;
        } else if is_jung(c) {
            self.jung = c;
        } else {
            self.jong = c;
        }
        self.stack.push(c);
    }

    fn commit_syllable(&mut self) {
        let s = self.preedit();
        self.commit.push_str(&s);
        self.clear();
    }

    fn process(&mut self, c: u32) {
        if self.jong != 0 {
            if is_cho(c) {
                let combined = combine(self.jong, cho_to_jong(c));
                if is_jong(combined) {
                    self.push(combined);
                } else {
                    self.commit_syllable();
                    self.push(c);
                }
            } else {
                // A vowel takes the last consonant of the final along into a new syllable.
                let last = self.stack.pop().unwrap_or(0);
                match self.stack.last().copied().filter(|&p| is_jong(p)) {
                    Some(first) => {
                        let tail = jong_tail(self.jong);
                        self.jong = first;
                        self.commit_syllable();
                        self.push(tail);
                    }
                    None => {
                        self.jong = 0;
                        self.commit_syllable();
                        self.push(jong_to_cho(last));
                    }
                }
                self.push(c);
            }
        } else if self.jung != 0 {
            if is_cho(c) {
                let jong = cho_to_jong(c);
                if self.cho != 0 && jong != 0 {
                    self.push(jong);
                } else {
                    self.commit_syllable();
                    self.push(c);
                }
            } else {
                let combined = combine(self.jung, c);
                if is_jung(combined) {
                    self.push(combined);
                } else {
                    self.commit_syllable();
                    self.push(c);
                }
            }
        } else if self.cho != 0 && is_cho(c) {
            let combined = combine(self.cho, c);
            if is_jong(combined) {
                // Two initials that make a final (ㄱ+ㅅ = ㄳ) turn the first into a final too.
                let first = self.stack.pop().unwrap_or(0);
                self.cho = 0;
                self.push(cho_to_jong(first));
                self.push(combined);
            } else {
                self.commit_syllable();
                self.push(c);
            }
        } else {
            self.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_becomes_the_keys_that_type_it() {
        assert_eq!(keys("ㅠㄱㅁㅍㄷ"), "brave");
        assert_eq!(keys("밀리의서재"), "alffldmltjwo");
        assert_eq!(keys("초개ㅡㄷ"), "chrome");
        assert_eq!(keys("꿀 값 뷁 ㅄ ㅒ"), "Rnf rkqt qnpfr qt O");
        assert_eq!(keys("Brave 1.2"), "Brave 1.2");
    }

    #[test]
    fn the_keys_of_every_syllable_type_it_again() {
        for syllable in (0xac00..=0xd7a3).filter_map(char::from_u32) {
            let mut a = Automaton::new();
            let mut typed = String::new();
            for key in keys(&syllable.to_string()).chars() {
                typed.push_str(&a.key(key).commit);
            }
            typed.push_str(&a.flush());
            assert_eq!(typed, syllable.to_string());
        }
    }

    fn typed(keys: &str) -> (String, String) {
        let mut a = Automaton::new();
        let mut commit = String::new();
        for k in keys.chars() {
            let step = if k == '~' { a.backspace() } else { a.key(k) };
            commit += &step.commit;
            if !step.consumed && k != '~' {
                commit.push(k);
            }
        }
        (commit, a.preedit())
    }

    #[test]
    fn everyday_words() {
        assert_eq!(typed("dkssudgktpdy"), ("안녕하세".into(), "요".into()));
        assert_eq!(typed("gksrmf"), ("한".into(), "글".into()));
        assert_eq!(typed("ekfrdms"), ("닭".into(), "은".into()));
    }

    #[test]
    fn backspace_undoes_one_keystroke() {
        assert_eq!(typed("dksw"), ("".into(), "앉".into()));
        assert_eq!(typed("dksw~"), ("".into(), "안".into()));
        // The vowel already carried ㅈ into a new syllable, so backspace leaves it there.
        assert_eq!(typed("dkswm~"), ("안".into(), "ㅈ".into()));
        assert_eq!(typed("rhk~"), ("".into(), "고".into()));
    }

    #[test]
    fn punctuation_commits_and_passes_through() {
        assert_eq!(typed("gks."), ("한.".into(), "".into()));
    }
}
