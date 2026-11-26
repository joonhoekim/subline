use std::{collections::HashMap, path::Path};

use zbus::zvariant::{OwnedObjectPath, OwnedValue};

pub(super) struct Wallpaper;

#[zbus::interface(name = "org.freedesktop.impl.portal.Wallpaper")]
impl Wallpaper {
    /// 0 when the picture is set, 2 when it could not be.
    #[zbus(name = "SetWallpaperURI")]
    fn set_wallpaper_uri(
        &self,
        _handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        uri: String,
        options: HashMap<String, OwnedValue>,
    ) -> u32 {
        let on = options
            .get("set-on")
            .and_then(|v| String::try_from(v.clone()).ok())
            .unwrap_or_default();
        if on == "lockscreen" {
            return 2;
        }
        match set_background(&uri) {
            Ok(path) => {
                tracing::info!(app_id, path = %path.display(), "background picture from the portal");
                0
            }
            Err(err) => {
                tracing::warn!(app_id, uri, err, "background picture from the portal");
                2
            }
        }
    }
}

/// Copies the picture to subline's own folder (an app's file, or the document portal's, may
/// go away) and names the copy in the settings file, which the compositor then reads.
fn set_background(uri: &str) -> Result<std::path::PathBuf, String> {
    let from = subline_desktop::picture::local_path(uri).ok_or("not a local file")?;
    image::ImageReader::open(&from)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .format()
        .ok_or("not a picture")?;
    let dir = subline_config::file::data_dir().join("backgrounds");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = from.file_name().ok_or("no file name")?;
    let to = dir.join(name);
    if !same_file(&from, &to) {
        std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
    }
    let config = subline_config::file::config_path();
    let text = subline_config::file::read_or_empty(&config).map_err(|e| e.to_string())?;
    let text = subline_config::edit_background_image(&text, &to.to_string_lossy())?;
    subline_config::file::write_atomic(&config, &text).map_err(|e| e.to_string())?;
    Ok(to)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .ok()
        .is_some_and(|a| b.canonicalize().ok() == Some(a))
}
