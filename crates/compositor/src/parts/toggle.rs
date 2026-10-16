//! Toggles: a filled shape, or a single dot lit or not.

use crate::look::{Toggle, parts};

pub fn toggle_dot() -> bool {
    parts().toggle == Toggle::Dot
}
