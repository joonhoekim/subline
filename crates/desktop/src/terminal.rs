//! The terminal Mod+Return and terminal apps open: the one chosen in the settings
//! (`launch.terminal`), then `$TERMINAL`, then xdg-terminal-exec, then the first known terminal
//! installed.

use std::ffi::OsStr;

use crate::in_path;

/// Program and the arguments that come before a command it should run.
const KNOWN: &[(&str, &str)] = &[
    ("subline-terminal", "run --"),
    // Debian's alternative: the terminal chosen there.
    ("x-terminal-emulator", "-e"),
    ("foot", ""),
    ("kitty", ""),
    ("alacritty", "-e"),
    ("ghostty", "-e"),
    ("wezterm", "start --"),
    ("ptyxis", "--"),
    ("gnome-terminal", "--"),
    ("kgx", "--"),
    ("konsole", "-e"),
    ("xfce4-terminal", "-x"),
    ("xterm", "-e"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    program: String,
    run: &'static str,
}

impl Terminal {
    pub fn program(&self) -> &str {
        &self.program
    }

    /// A shell command opening it, running `command` when there is one.
    pub fn command(&self, command: Option<&str>) -> String {
        match command {
            Some(command) if self.run.is_empty() => format!("{} {command}", self.program),
            Some(command) => format!("{} {} {command}", self.program, self.run),
            None => self.program.clone(),
        }
    }
}

/// The terminal for `chosen` (the setting; empty: found on its own).
pub fn find(chosen: &str) -> Option<Terminal> {
    let found = choose(
        Some(chosen)
            .into_iter()
            .chain(std::env::var("TERMINAL").ok().as_deref()),
        std::env::var_os("PATH").as_deref(),
    );
    if found.is_none() {
        tracing::warn!(
            "no terminal: choose one in the settings, set TERMINAL or install xdg-terminal-exec or a known terminal"
        );
    }
    found
}

/// The known terminals installed, in the order one is found on its own.
pub fn installed() -> Vec<&'static str> {
    let path = std::env::var_os("PATH");
    KNOWN
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| in_path(name, path.as_deref()))
        .collect()
}

fn choose<'a>(named: impl IntoIterator<Item = &'a str>, path: Option<&OsStr>) -> Option<Terminal> {
    if let Some(program) = named.into_iter().map(str::trim).find(|t| !t.is_empty()) {
        let name = program.rsplit('/').next().unwrap_or(program);
        let run = KNOWN
            .iter()
            .find(|(known, _)| *known == name)
            .map_or("-e", |(_, run)| run);
        return Some(Terminal {
            program: program.to_owned(),
            run,
        });
    }
    std::iter::once(("xdg-terminal-exec", ""))
        .chain(KNOWN.iter().copied())
        .find(|(name, _)| in_path(name, path))
        .map(|(name, run)| Terminal {
            program: name.to_owned(),
            run,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_path(names: &[&str]) -> (std::path::PathBuf, std::ffi::OsString) {
        let root = std::env::temp_dir().join(format!(
            "subline-terminal-{}-{}",
            std::process::id(),
            names.join("-")
        ));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        for (i, name) in names.iter().enumerate() {
            std::fs::write(if i % 2 == 0 { &a } else { &b }.join(name), "").unwrap();
        }
        (
            root.clone(),
            std::env::join_paths([a, root.join("missing"), b]).unwrap(),
        )
    }

    #[test]
    fn the_variable_wins_then_xdg_terminal_exec_then_the_list() {
        let (root, path) = fake_path(&["kitty", "xdg-terminal-exec", "foot"]);
        let path = Some(path.as_os_str());
        assert_eq!(
            choose([" ", "alacritty"], path)
                .unwrap()
                .command(Some("htop")),
            "alacritty -e htop"
        );
        assert_eq!(
            choose(["  "], path).unwrap().command(Some("htop")),
            "xdg-terminal-exec htop"
        );
        assert_eq!(choose([], path).unwrap().command(None), "xdg-terminal-exec");
        assert_eq!(
            choose(["subline-terminal", "kitty"], path)
                .unwrap()
                .command(Some("htop")),
            "subline-terminal run -- htop",
            "the setting before the variable"
        );
        assert_eq!(
            choose(["/opt/bin/wezterm"], path)
                .unwrap()
                .command(Some("htop")),
            "/opt/bin/wezterm start -- htop"
        );
        assert_eq!(
            choose(["my-term"], path).unwrap().command(Some("htop")),
            "my-term -e htop"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_first_known_terminal_installed() {
        let (root, path) = fake_path(&["gnome-terminal", "x-terminal-emulator"]);
        assert_eq!(
            choose([], Some(&path)).unwrap().command(Some("vim")),
            "x-terminal-emulator -e vim"
        );
        std::fs::remove_dir_all(&root).unwrap();
        let (root, path) = fake_path(&["xterm", "gnome-terminal"]);
        assert_eq!(
            choose([], Some(&path)).unwrap().command(Some("vim")),
            "gnome-terminal -- vim"
        );
        std::fs::remove_dir_all(&root).unwrap();
        let (root, path) = fake_path(&["wezterm"]);
        assert_eq!(
            choose([], Some(&path)).unwrap().command(Some("vim")),
            "wezterm start -- vim"
        );
        assert_eq!(choose([], Some(&path)).unwrap().command(None), "wezterm");
        std::fs::remove_dir_all(&root).unwrap();
        let (root, path) = fake_path(&["foot", "subline-terminal"]);
        assert_eq!(
            choose([], Some(&path)).unwrap().command(None),
            "subline-terminal"
        );
        std::fs::remove_dir_all(&root).unwrap();
        let (root, path) = fake_path(&["not-a-terminal"]);
        assert_eq!(choose([], Some(&path)), None);
        assert_eq!(choose([], None), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
