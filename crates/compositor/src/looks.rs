//! Which look the shell is drawn in: `appearance.look`, a built-in one or a file of one's own read
//! again whenever it changes. An unknown name or a broken file draws the default, with one warning.

use subline_config::file::Watch;
use subline_look::{self as look, Look, file as look_file};

use crate::state::Subline;

#[derive(Default)]
pub struct Looks {
    name: Option<String>,
    watch: Option<Watch>,
    warned: Option<String>,
}

impl Looks {
    /// The look `name` says, read now.
    fn load(&mut self, name: &str) -> Look {
        if let Some(look) = look::built_in(name) {
            self.warned = None;
            return look;
        }
        let result = match &self.watch {
            None => Err(format!("not a look: {} or a file's name of letters, digits, - and _", look::BUILT_IN.join(", "))),
            Some(watch) => look_file::load(&watch.path).map_err(|e| format!("{}: {e}", watch.path.display())),
        };
        match result {
            Ok(look) => {
                self.warned = None;
                look
            }
            Err(why) => {
                let warning = format!("{name}: {why}");
                if self.warned.as_ref() != Some(&warning) {
                    tracing::warn!(look = name, why, "appearance.look: drawn in the default look");
                    self.warned = Some(warning);
                }
                look::default()
            }
        }
    }
}

impl Subline {
    pub fn look_choose(&mut self) {
        let name = self.settings.text("appearance.look").to_owned();
        if self.looks.name.as_deref() == Some(name.as_str()) {
            return;
        }
        self.looks.watch = look_file::path(&name).map(Watch::new);
        let look = self.looks.load(&name);
        self.looks.name = Some(name);
        self.look_set(look);
    }

    /// A look file of one's own changed: drawn anew.
    pub fn look_poll(&mut self) {
        if !self.looks.watch.as_mut().is_some_and(Watch::changed) {
            return;
        }
        let name = self.looks.name.clone().unwrap_or_default();
        let look = self.looks.load(&name);
        self.look_set(look);
    }

    fn look_set(&mut self, look: Look) {
        if look::set(look) {
            tracing::info!(base = look.base, "look");
            if self.paint.set_mono(look.parts.font == look::Font::Mono) {
                self.osk.baked.forget();
                self.home.forget_apps();
            }
            self.layouts_changed();
            self.request_redraw();
            self.accent_tell();
        }
    }
}
