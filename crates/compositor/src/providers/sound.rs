//! Feedback sounds from the freedesktop sound theme, each played by a child process that nothing
//! waits on but a thread of its own.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

/// `name`'s file in the freedesktop theme, wherever the data directories have it.
fn theme_file(name: &str) -> Option<PathBuf> {
    crate::desktop::data_dirs()
        .into_iter()
        .map(|dir| {
            dir.join("sounds/freedesktop/stereo")
                .join(format!("{name}.oga"))
        })
        .find(|p| p.is_file())
}

/// Plays `name` with pw-play, or the program `SUBLINE_SOUND_CMD` names, given the file; without
/// the file, nothing.
pub fn play(name: &str) {
    let Some(file) = theme_file(name) else {
        tracing::debug!(name, "no such sound");
        return;
    };
    let program = std::env::var_os("SUBLINE_SOUND_CMD").unwrap_or_else(|| "pw-play".into());
    match Command::new(&program)
        .arg(&file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("sound".into())
                .spawn(move || child.wait());
        }
        Err(err) => tracing::debug!(%err, ?program, "sound not played"),
    }
}
