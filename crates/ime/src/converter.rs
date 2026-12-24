use crate::keys::Key;
use subline_ime::{Engine, State};

/// Why a request came to nothing. No message carries anything that was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The engine lives; its state is empty.
    Refused(String),
    /// The engine is gone, and this process goes with it.
    Dead(String),
}

pub type Answer = Result<State, Fault>;

/// An engine, one composition at a time.
pub trait Converter {
    /// Starts empty. The first time an engine is opened it has to have converted something.
    fn open(&mut self, engine: &Engine, learn: bool) -> Result<(), Fault>;
    fn key(&mut self, key: Key) -> Answer;
    fn text(&mut self, text: &str) -> Answer;
    fn cycle_kana(&mut self) -> Answer;
    fn select(&mut self, id: i32) -> Answer;
    fn more(&mut self, count: usize) -> Answer;
    fn reset(&mut self) -> Result<(), Fault>;
    /// Nothing was asked for a while: time to write down what was learned.
    fn idle(&mut self) {}
}

/// How many candidates to tell: all pages up to the one with the focus, and as many as asked for
/// within reason.
pub fn told(asked: Option<usize>, focus: Option<usize>, page: usize) -> usize {
    const MOST: usize = 500;
    let pages = (focus.unwrap_or(0) / page.max(1) + 1) * page.max(1);
    asked.map_or(pages, |asked| asked.min(MOST).max(pages))
}

#[cfg(test)]
mod tests {
    use super::told;

    #[test]
    fn the_page_with_the_focus_is_told_however_far_it_is() {
        assert_eq!(told(None, None, 9), 9);
        assert_eq!(told(None, Some(9), 9), 18);
        assert_eq!(told(None, Some(504), 9), 513);
        assert_eq!(told(Some(25), Some(504), 9), 513);
        assert_eq!(told(Some(25), Some(0), 9), 25);
        assert_eq!(told(Some(10_000), Some(0), 9), 500);
    }
}
