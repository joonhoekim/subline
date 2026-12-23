//! Text size, cursor size and theme and reduced motion: the shell's own (its text, its cursor, its
//! springs) and, as the accent is, told to apps through gsettings when `appearance.sync_apps` is
//! on. A cursor theme of subline's form is written out as an Xcursor theme first, which is what
//! apps that draw their own cursor read.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use subline_config::MotionLevel;
use subline_cursor::{Colours, Cursors};

use crate::state::Subline;

/// What `appearance.motion = "reduced"` (and `"off"`, for what still moves) makes of the shell's springs.
const REDUCED_PACE: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Told {
    text_scale: f64,
    cursor_size: u32,
    animations: bool,
}

/// The cursor theme apps were told of.
#[derive(Debug, Clone, PartialEq)]
struct ToldCursor {
    name: String,
    /// How many themes had been read (`Cursor::read`): one's own file changed since is told anew.
    read: u64,
    colours: Colours,
}

#[derive(Default)]
pub struct Access {
    told: Option<Told>,
    told_cursor: Option<ToldCursor>,
    pub cursor_size: u32,
}

impl Subline {
    /// After the settings change: the shell follows at once, apps when told.
    pub fn access_apply(&mut self) {
        let s = &self.settings;
        let (text_scale, cursor_size, motion) = (
            s.number("appearance.text_scale"),
            s.number("appearance.cursor_size").round() as u32,
            s.chosen::<MotionLevel>("appearance.motion"),
        );
        let reduce = motion != MotionLevel::Full;
        subline_motion::set_pace(if reduce { REDUCED_PACE } else { 1.0 });
        subline_motion::set_off(motion == MotionLevel::Off);
        if self.paint.set_text_scale(text_scale) {
            self.osk.baked.forget();
            self.home.forget_apps();
            self.layouts_changed();
            self.request_redraw();
        }
        self.access.cursor_size = cursor_size;
        self.cursor.still = reduce;
        // Not the greeter: telling waits for the session, as the accent's does.
        if !self.accent.tell || !self.settings.flag("appearance.sync_apps") {
            return;
        }
        self.cursor_theme_tell();
        let told = Told {
            text_scale,
            cursor_size,
            animations: !reduce,
        };
        if self.access.told == Some(told) {
            return;
        }
        self.access.told = Some(told);
        std::thread::spawn(move || {
            crate::accent::gsettings_set(
                "text-scaling-factor",
                &format!("{:?}", (told.text_scale * 100.0).round() / 100.0),
            );
            crate::accent::gsettings_set("cursor-size", &told.cursor_size.to_string());
            crate::accent::gsettings_set(
                "enable-animations",
                if told.animations { "true" } else { "false" },
            );
        });
    }

    /// The cursor theme's name to apps, where they are told of one.
    pub fn cursor_theme_for_apps(&self) -> Option<String> {
        let name = self.settings.text("appearance.cursor_theme");
        (self.accent.tell && self.settings.flag("appearance.sync_apps") && !name.is_empty())
            .then(|| subline_cursor::name_for_apps(name))
            .flatten()
    }

    fn cursor_theme_tell(&mut self) {
        let told = ToldCursor {
            name: self.settings.text("appearance.cursor_theme").to_owned(),
            read: self.cursor.read,
            colours: Self::cursor_colours(),
        };
        if self.access.told_cursor.as_ref() == Some(&told) {
            return;
        }
        self.access.told_cursor = Some(told.clone());
        let turn = CURSORS_ASKED.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || tell_cursor_theme(&told, turn));
    }
}

/// Counts the cursor themes to be told, so that of several chosen in a row the last one stays.
static CURSORS_ASKED: AtomicU64 = AtomicU64::new(0);
static CURSOR_TELLING: Mutex<()> = Mutex::new(());

/// Off the compositor's thread: writing a theme out and gsettings take a while.
fn tell_cursor_theme(told: &ToldCursor, turn: u64) {
    let _one_at_a_time = CURSOR_TELLING.lock();
    if CURSORS_ASKED.load(Ordering::SeqCst) != turn {
        return;
    }
    const KEY: &str = "cursor-theme";
    let Some(now) = crate::accent::gsettings_get(KEY) else {
        return;
    };
    let handed = Handed::read().filter(|h| h.told == now);
    if told.name.is_empty() {
        // What was there before comes back; what someone chose since stays.
        if let Some(handed) = handed {
            crate::accent::gsettings_set(KEY, &handed.before);
        }
        let _ = std::fs::remove_file(Handed::path());
        return;
    }
    let name = match subline_cursor::load(&told.name) {
        Ok(Cursors::Installed(_)) => told.name.clone(),
        Ok(Cursors::Drawn(theme)) => {
            match subline_cursor::export::write_for_apps(&told.name, &theme, told.colours) {
                Ok(name) => name,
                Err(err) => {
                    tracing::warn!(name = told.name, %err, "cursor theme: not written for apps");
                    return;
                }
            }
        }
        // Told where it was read for the shell.
        Err(_) => return,
    };
    let handed = Handed {
        told: name,
        before: handed.map_or(now, |h| h.before),
    };
    if let Err(err) = handed.write() {
        tracing::warn!(%err, "cursor theme: what apps had is not kept, so they are not told");
        return;
    }
    crate::accent::gsettings_set(KEY, &handed.told);
}

/// The cursor theme told to apps and the one they had before it, kept across sessions.
struct Handed {
    told: String,
    before: String,
}

impl Handed {
    fn path() -> std::path::PathBuf {
        subline_config::file::state_dir().join("cursor-theme")
    }

    /// Two lines: a theme's name is a folder's, on one.
    fn read() -> Option<Self> {
        let text = std::fs::read_to_string(Self::path()).ok()?;
        let (told, before) = text.trim_end_matches('\n').split_once('\n')?;
        Some(Self {
            told: told.to_owned(),
            before: before.to_owned(),
        })
    }

    fn write(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        subline_config::file::write_atomic(&path, &format!("{}\n{}\n", self.told, self.before))
    }
}
