//! The themes there are to choose from: the built-in ones, one's own and those installed.

use subline_config::file::Folder;

use crate::{
    art::{Colours, Image},
    builtin::{BUILT_IN, built_in},
    installed::{self, Installed},
    play::{Part, Timing},
    shape::Icon,
    theme::{self, Theme},
};

/// `$XDG_CONFIG_HOME/subline/cursors/<name>/theme.toml`, beside its pictures.
pub const FOLDER: Folder = {
    let mut folder = Folder::of_folders("cursors", BUILT_IN, "theme.toml");
    folder.max_bytes = 512 * 1024;
    folder
};

/// Folders of themes written out for other programs begin with this.
const EXPORTED: &str = "subline-";

/// The Xcursor theme subline's theme `name` is to other programs.
pub fn exported_name(name: &str) -> String {
    format!("{EXPORTED}{name}")
}

/// A theme to draw from.
pub enum Cursors {
    Drawn(Theme),
    Installed(Installed),
}

impl Cursors {
    /// The installed theme `name`; what it has none of falls to those it inherits.
    pub fn installed(name: &str) -> Self {
        Self::Installed(Installed::new(name))
    }

    pub fn timing(&mut self, icon: Icon, px: u32) -> Timing {
        match self {
            Self::Drawn(theme) => theme.timing(icon),
            Self::Installed(theme) => theme.timing(icon, px),
        }
    }

    /// A frame for a cursor `px` pixels in size.
    pub fn image(
        &mut self,
        icon: Icon,
        part: Part,
        index: usize,
        px: u32,
        colours: &Colours,
    ) -> Option<Image> {
        match self {
            Self::Drawn(theme) => theme.image(icon, part, index, px, colours),
            Self::Installed(theme) => match part {
                Part::Frames => theme.image(icon, index, px),
                Part::Moving | Part::Rest => None,
            },
        }
    }

    pub fn follows_look(&self) -> bool {
        match self {
            Self::Drawn(theme) => theme.follows_look(),
            Self::Installed(_) => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    BuiltIn,
    Own,
    Installed,
}

/// A theme to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// As written in the settings.
    pub name: String,
    pub title: String,
    pub origin: Origin,
}

/// The theme programs take where none is chosen. What subline itself told them does not count: the
/// settings app has that in its environment.
pub fn system_theme() -> String {
    std::env::var("XCURSOR_THEME")
        .ok()
        .filter(|name| !name.is_empty() && !name.starts_with(EXPORTED))
        .unwrap_or_else(|| "Adwaita".into())
}

/// Where the theme `name` would come from: a built-in one, one's own, an installed one.
fn origin(name: &str) -> Option<Origin> {
    if BUILT_IN.contains(&name) {
        Some(Origin::BuiltIn)
    } else if FOLDER.path(name).is_some_and(|p| p.is_file()) {
        Some(Origin::Own)
    } else {
        installed::is_installed(name).then_some(Origin::Installed)
    }
}

/// What the theme `name` is to other programs: as it was written out, for those of subline's own
/// form. None for one that is not there, or not (yet) where programs look.
pub fn name_for_apps(name: &str) -> Option<String> {
    let name = match origin(name)? {
        Origin::BuiltIn | Origin::Own => exported_name(name),
        Origin::Installed => return Some(name.to_owned()),
    };
    installed::is_installed(&name).then_some(name)
}

/// Reads the theme `name`, wherever it comes from.
pub fn load(name: &str) -> Result<Cursors, String> {
    match origin(name) {
        Some(Origin::BuiltIn) => built_in(name).ok_or_else(|| "no such theme".into()),
        Some(Origin::Own) => own(name),
        Some(Origin::Installed) => return Ok(Cursors::installed(name)),
        None => Err(format!(
            "{name:?} is not a built-in cursor theme, one in {} nor one installed",
            FOLDER.dir().display()
        )),
    }
    .map(Cursors::Drawn)
}

/// Reads one's own theme `name` and the pictures beside it.
fn own(name: &str) -> Result<Theme, String> {
    let path = FOLDER.path(name).ok_or("not a theme's name")?;
    read(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads the theme at `path`, its `theme.toml`.
pub fn read(path: &std::path::Path) -> Result<Theme, String> {
    let dir = path.parent().ok_or("no folder")?;
    let picture = |file: &str| {
        let at = dir.join(file);
        let meta = std::fs::metadata(&at).map_err(|e| format!("{file}: {e}"))?;
        if !meta.is_file() || meta.len() > FOLDER.max_bytes {
            return Err(format!(
                "{file}: not a file of up to {} bytes",
                FOLDER.max_bytes
            ));
        }
        std::fs::read(&at).map_err(|e| format!("{file}: {e}"))
    };
    theme::parse(&FOLDER.read(path)?, picture, built_in)
}

/// Every theme to choose from: built in, one's own, installed. A broken one of one's own is
/// listed by its folder's name, so that choosing it tells what is wrong.
pub fn listed() -> Vec<Listed> {
    let titled = |name: &str, title: String, origin| Listed {
        name: name.to_owned(),
        title: if title.is_empty() {
            name.to_owned()
        } else {
            title
        },
        origin,
    };
    let built_ins = BUILT_IN
        .iter()
        .filter_map(|name| built_in(name).map(|theme| titled(name, theme.title, Origin::BuiltIn)));
    let own = FOLDER.found().into_iter().map(|name| {
        let title = own(&name).map(|t| t.title).unwrap_or_default();
        titled(&name, title, Origin::Own)
    });
    let installed = installed::names()
        .into_iter()
        .filter(|n| !n.starts_with(EXPORTED))
        .map(|n| titled(&n, String::new(), Origin::Installed));
    built_ins.chain(own).chain(installed).collect()
}
