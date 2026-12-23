//! `subline cursor`: the themes there are, whether one reads, and one written out for another
//! system.

use std::path::{Path, PathBuf};

use subline_config::Settings;

use crate::{
    art::Colours,
    export::{Export, Form},
    pick::{self, Cursors, Origin},
};

pub const USAGE: &str = "usage: subline cursor list
       subline cursor check FOLDER
       subline cursor export NAME --to xcursor|windows|macos [FOLDER]";

/// Runs the command line after `subline cursor`, giving what to print.
pub fn run(args: &[String]) -> Result<String, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["list"] => Ok(list()),
        ["check", folder] => check(Path::new(folder)),
        ["export", name, "--to", form] => export(name, form, None),
        ["export", name, "--to", form, folder] => export(name, form, Some(folder)),
        _ => Err(USAGE.into()),
    }
}

fn list() -> String {
    pick::listed()
        .iter()
        .map(|t| {
            let origin = match t.origin {
                Origin::BuiltIn => "built in",
                Origin::Own => "own",
                Origin::Installed => "installed",
            };
            format!("{}\t{origin}\t{}", t.name, t.title)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn check(folder: &Path) -> Result<String, String> {
    let theme = pick::read(&folder.join("theme.toml"))?;
    let own: Vec<&str> = crate::SHAPES
        .iter()
        .filter(|s| theme.has(s.icon))
        .map(|s| s.icon.name())
        .collect();
    Ok(format!("{}: reads, with {}", theme.title, own.join(", ")))
}

/// In the accent set now, for a theme that takes the look's colours.
fn export(name: &str, form: &str, folder: Option<&str>) -> Result<String, String> {
    let form = Form::named(form).ok_or_else(|| {
        let names = Form::ALL.map(Form::name).join(", ");
        format!("{form:?}: not one of {names}")
    })?;
    let Cursors::Drawn(theme) = pick::load(name)? else {
        return Err(format!("{name} is an installed Xcursor theme already"));
    };
    let text = subline_config::file::read_or_empty(&subline_config::file::config_path())
        .map_err(|e| e.to_string())?;
    let export = Export {
        name,
        theme: &theme,
        colours: Colours {
            accent: Settings::parse(&text).0.accent(),
            ..Colours::default()
        },
    };
    let dir = folder.map_or_else(
        || PathBuf::from(format!("subline-{name}-{}", form.name())),
        PathBuf::from,
    );
    export
        .write(form, &dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(format!("{}\n{}", dir.display(), next_step(form, name)))
}

/// What to do with what was written.
fn next_step(form: Form, name: &str) -> String {
    match form {
        Form::Xcursor => {
            format!("Put the folder in ~/.local/share/icons as subline-{name} and choose it there.")
        }
        Form::Windows => "Right-click install.inf and choose Install; then choose the scheme in \
                          Mouse Properties, Pointers."
            .into(),
        Form::Macos => "Open the .cape in Mousecape and apply it.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_line(line: &str) -> Result<String, String> {
        let args: Vec<String> = line.split(' ').map(str::to_owned).collect();
        run(&args)
    }

    #[test]
    fn a_wrong_line_is_told() {
        assert_eq!(run_line("fly").unwrap_err(), USAGE);
        assert!(
            run_line("export cat --to amiga")
                .unwrap_err()
                .contains("windows")
        );
        assert!(run_line("export no-such-theme-here --to macos").is_err());
    }

    #[test]
    fn a_theme_is_written_in_every_form() {
        let dir = std::env::temp_dir().join(format!("subline-cursor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (form, file) in [
            (Form::Xcursor, "cursors/left_ptr"),
            (Form::Windows, "Wait.ani"),
            (Form::Macos, "subline-cat.cape"),
        ] {
            let to = dir.join(form.name());
            run_line(&format!("export cat --to {} {}", form.name(), to.display())).unwrap();
            assert!(to.join(file).is_file(), "{form:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
