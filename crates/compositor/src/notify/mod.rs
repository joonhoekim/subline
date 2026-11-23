//! Notification server (`org.freedesktop.Notifications`): banners under the top bar, cards in the panel.

mod image;
mod model;
mod server;
mod touch;
mod view;

use self::{image::*, model::*, server::*, touch::*, view::*};

pub use model::{Bus, Notes, NotesView};
pub use view::{LIST_PAD, notes_width};
