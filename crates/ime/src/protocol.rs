use serde::{Deserialize, Serialize};

/// No line of either side is longer, its end included.
pub const LINE_LIMIT: usize = 1 << 20;

/// What converts: mozc, or librime with a schema.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    Mozc,
    Rime(String),
}

/// Its name on the command line of `subline-ime`: `mozc`, `rime:luna_pinyin_simp`.
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Engine::Mozc => f.write_str("mozc"),
            Engine::Rime(schema) => write!(f, "rime:{schema}"),
        }
    }
}

impl Engine {
    /// Debian's and Ubuntu's packages that it needs, where they have them.
    pub fn packages(&self) -> Option<&'static str> {
        match self {
            Engine::Mozc => Some("mozc-server"),
            Engine::Rime(schema) => match schema.as_str() {
                "luna_pinyin_simp" | "luna_pinyin_tw" => {
                    Some("librime1t64 libopencc-data rime-data-luna-pinyin")
                }
                "bopomofo_tw" => {
                    Some("librime1t64 libopencc-data rime-data-luna-pinyin rime-data-bopomofo")
                }
                "cangjie5" => {
                    Some("librime1t64 libopencc-data rime-data-luna-pinyin rime-data-cangjie5")
                }
                _ => None,
            },
        }
    }
}

impl std::str::FromStr for Engine {
    type Err = String;
    fn from_str(name: &str) -> Result<Engine, String> {
        match name.split_once(':') {
            None if name == "mozc" => Ok(Engine::Mozc),
            Some(("rime", schema)) if !schema.is_empty() => Ok(Engine::Rime(schema.into())),
            None | Some(_) => Err(format!("no engine '{name}': mozc or rime:<schema>")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Starts empty; also changes the engine, or whether it learns.
    Open {
        engine: Engine,
        learn: bool,
    },
    /// A key without Ctrl, Alt or Super: its keysym, and the character a US keyboard has there.
    Key {
        sym: u32,
        shift: bool,
        us: Option<char>,
    },
    /// Kana as they are, from the flick board.
    Text {
        text: String,
    },
    /// The last kana to its voiced, half-voiced or small form, and round.
    CycleKana,
    /// A tap on a candidate. The engine decides how much of the text it also commits.
    Select {
        id: i32,
    },
    /// At least so many candidates, from the first. The focus stays.
    More {
        count: u32,
    },
    Reset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    State(State),
    /// The request could not be done. The helper lives and its state is empty.
    Error {
        what: String,
    },
}

/// All there is to show, never a difference.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// False when the key is the application's.
    pub handled: bool,
    /// Text to insert before the preedit, and before a key that was not handled.
    pub commit: String,
    pub preedit: Preedit,
    pub candidates: Option<Candidates>,
    /// What to commit if the composition is interrupted now: the text shown, without the
    /// separators the engine put in.
    pub rest: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preedit {
    pub segments: Vec<Segment>,
    /// In UTF-8 bytes of the joined text.
    pub cursor: usize,
}

impl Preedit {
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub text: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// As typed.
    Plain,
    Converted,
    /// The part the candidates are for.
    Active,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidates {
    /// From the first.
    pub items: Vec<Item>,
    /// An index in `items`.
    pub focus: Option<usize>,
    /// Rows on a page.
    pub page: usize,
    /// There are more than `items`.
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: i32,
    pub text: String,
    pub note: String,
    /// The key that picks it now, or empty.
    pub label: String,
}

/// The helper's first line, when the engines it was asked to warm up are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ready {
    pub ready: bool,
}

/// One entry of the array `subline-ime --probe` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    pub engine: Engine,
    /// Why it cannot be used, or nothing when it converted.
    pub why_not: Option<String>,
}
