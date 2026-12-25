//! Two-set Hangul: `subline-hangul` behind the crate's interface. It reads the keys' places.

use subline_hangul::Automaton;

use crate::{Key, Method, Step};

#[derive(Default)]
pub(crate) struct Hangul {
    automaton: Automaton,
    preedit: String,
}

impl Hangul {
    fn step(&mut self, step: subline_hangul::Step) -> Step {
        self.preedit.clone_from(&step.preedit);
        Step {
            taken: step.consumed,
            commit: step.commit,
            preedit: step.preedit,
        }
    }
}

impl Method for Hangul {
    fn key(&mut self, key: Key) -> Step {
        match key.us {
            Some(us) => {
                let step = self.automaton.key(us);
                self.step(step)
            }
            None => Step {
                commit: self.flush(),
                ..Step::default()
            },
        }
    }

    fn backspace(&mut self) -> Step {
        let step = self.automaton.backspace();
        self.step(step)
    }

    fn flush(&mut self) -> String {
        self.preedit.clear();
        self.automaton.flush()
    }

    fn preedit(&self) -> &str {
        &self.preedit
    }
}
