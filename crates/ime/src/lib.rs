//! The conversion engines for Japanese and Chinese: what the compositor and `subline-ime`, the
//! process the engines run in, say to each other, and the compositor's end of it.
//!
//! One JSON object a line. The helper first says `{"ready":true}`; after that every request has
//! exactly one reply, in order.

mod link;
mod protocol;

pub use link::{Link, Lost, START_LIMIT, Start, program};
pub use protocol::{
    Candidates, Engine, Item, Kind, LINE_LIMIT, Preedit, Probe, Ready, Reply, Request, Segment,
    State,
};
