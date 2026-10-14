//! The xdg-desktop-portal backend for what only the compositor knows: setting the background
//! picture (Files' "Set as Background") and the appearance apps follow (dark style, accent).
//! The portal finds it through `subline.portal`.

mod settings;
mod wallpaper;

use std::sync::OnceLock;

pub use settings::appearance;

const NAME: &str = "org.freedesktop.impl.portal.desktop.subline";
const PATH: &str = "/org/freedesktop/portal/desktop";

static BUS: OnceLock<zbus::blocking::Connection> = OnceLock::new();

/// Serves the backend on the session bus for as long as the compositor runs.
pub fn serve() {
    let spawned = std::thread::Builder::new().name("portal".into()).spawn(|| {
        let built = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at(PATH, wallpaper::Wallpaper))
            .and_then(|b| b.serve_at(PATH, settings::Settings))
            .and_then(|b| b.name(NAME))
            .and_then(|b| b.build());
        match built {
            Ok(conn) => {
                let _ = BUS.set(conn);
                loop {
                    std::thread::park();
                }
            }
            Err(err) => tracing::warn!(%err, "no portal backend"),
        }
    });
    if let Err(err) = spawned {
        tracing::warn!(%err, "no portal backend");
    }
}
