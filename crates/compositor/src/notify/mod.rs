//! Notification server (`org.freedesktop.Notifications`): banners under the top bar, cards in the panel.

mod image;
mod model;
mod server;
mod touch;
mod view;

use self::{image::*, model::*, server::*, touch::*, view::*};

pub use model::{Notes, NotesView};
pub(crate) use touch::swipe_end;
pub use view::{LIST_PAD, NOTE_W, notes_width};
pub(crate) use view::{chosen_ring, fade};
