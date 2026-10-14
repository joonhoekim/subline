//! Long presses on the event loop: the timer that hands a press back when its time comes.

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use smithay::reexports::calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};
pub use subline_shell::touch::*;

use crate::state::{State, Subline};

/// Long presses armed whose time has not come yet; a test holds a finger until there are none.
pub static LONG_PRESSES_WAITING: AtomicU32 = AtomicU32::new(0);

/// A long press from now. Its timer fires once with the press and `token`.
pub fn long_press<T: Clone + 'static>(handle: &LoopHandle<'static, State>, after: Duration, token: T, fire: fn(&mut Subline, LongPress, T)) -> LongPress {
    let press = LongPress::new(after);
    LONG_PRESSES_WAITING.fetch_add(1, Ordering::Relaxed);
    let _ = handle.insert_source(Timer::from_duration(after), move |_, _, state| {
        LONG_PRESSES_WAITING.fetch_sub(1, Ordering::Relaxed);
        fire(state, press, token.clone());
        TimeoutAction::Drop
    });
    press
}
