//! The apps made on this page: desktop entries in the user's applications folder, marked as
//! made here, written from a name, a command, an icon and whether it runs in a terminal.

use std::path::{Path, PathBuf};

use crate::installed::entry_keys;

/// Marks an entry as made on this page: only those are listed, changed and removed here.
const MARK: &str = "X-Subline-Own";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Launcher {
    pub name: String,
    /// As typed: a program and its arguments, or anything `sh -c` takes.
    pub command: String,
    /// An icon name or a picture's path; empty for none.
    pub icon: String,
    pub terminal: bool,
}

/// `$XDG_DATA_HOME/applications`.
pub fn user_dir() -> PathBuf {
    subline_desktop::data_dirs().remove(0).join("applications")
}

/// A desktop entry's string, escaped (`\\`, `\n`, `\t`, `\r`).
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

/// The characters an Exec argument has to be quoted for.
const RESERVED: &[char] = &[
    '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`',
];

/// The command as an Exec value: its words as they are when none needs quoting, else handed
/// to `sh -c` in one quoted argument. `%` is doubled, not a field code.
pub fn exec_of(command: &str) -> String {
    let command = command.trim();
    let exec = if command.contains(RESERVED) {
        let quoted: String = command
            .chars()
            .flat_map(|c| {
                if matches!(c, '"' | '`' | '$' | '\\') {
                    vec!['\\', c]
                } else {
                    vec![c]
                }
            })
            .collect();
        format!("sh -c \"{quoted}\"")
    } else {
        command.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    exec.replace('%', "%%")
}

/// The command an Exec value written by [`exec_of`] came from.
pub fn command_of(exec: &str) -> String {
    let exec = exec.replace("%%", "%");
    let Some(inner) = exec
        .strip_prefix("sh -c \"")
        .and_then(|e| e.strip_suffix('"'))
    else {
        return exec;
    };
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some('"' | '`' | '$' | '\\')) => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

/// The keys this page writes; an entry's other keys (StartupWMClass, Comment) are kept.
fn ours(key: &str) -> bool {
    let base = key.split('[').next().unwrap_or(key);
    matches!(
        base,
        "Type" | "Name" | "Exec" | "Icon" | "Terminal" | "TryExec"
    ) || base == MARK
}

/// The entry for `l`, keeping what `old` (the entry it replaces) had besides.
pub fn to_entry(l: &Launcher, old: Option<&str>) -> String {
    let mut text = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\n",
        escape(l.name.trim()),
        escape(&exec_of(&l.command))
    );
    if !l.icon.trim().is_empty() {
        text.push_str(&format!("Icon={}\n", escape(l.icon.trim())));
    }
    if l.terminal {
        text.push_str("Terminal=true\n");
    }
    let (mut kept, mut groups) = (String::new(), String::new());
    let mut group = None;
    for line in old.unwrap_or_default().lines() {
        let t = line.trim();
        if t.starts_with('[') {
            group = Some(t == "[Desktop Entry]");
        }
        match group {
            Some(false) => groups.push_str(&format!("{line}\n")),
            Some(true) if t.split_once('=').is_some_and(|(k, _)| !ours(k.trim())) => {
                kept.push_str(&format!("{line}\n"))
            }
            _ => {}
        }
    }
    text.push_str(&kept);
    text.push_str(&format!("{MARK}=true\n"));
    if !groups.is_empty() {
        text.push_str(&format!("\n{groups}"));
    }
    text
}

/// The launcher an entry made here describes; `None` for any other entry.
pub fn from_entry(text: &str) -> Option<Launcher> {
    let keys = entry_keys(text);
    if keys.get(MARK).is_none_or(|v| v != "true") {
        return None;
    }
    let get = |k: &str| {
        keys.get(k)
            .map(|v| subline_desktop::unescape(v))
            .unwrap_or_default()
    };
    Some(Launcher {
        name: get("Name"),
        command: command_of(&get("Exec")),
        icon: get("Icon"),
        terminal: get("Terminal") == "true",
    })
}

/// A file name for a new launcher, from its name's letters and digits, not one of `taken`.
pub fn file_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let stem = if words.is_empty() {
        "app".to_owned()
    } else {
        words.join("-")
    };
    (1..)
        .map(|n| {
            if n == 1 {
                format!("own-{stem}.desktop")
            } else {
                format!("own-{stem}-{n}.desktop")
            }
        })
        .find(|f| !taken(f))
        .expect("a free name")
}

/// The launchers in `dir`, by file name.
pub fn list(dir: &Path) -> Vec<(String, Launcher)> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(String, Launcher)> = files
        .flatten()
        .filter_map(|f| {
            let file = f
                .file_name()
                .into_string()
                .ok()
                .filter(|n| n.ends_with(".desktop"))?;
            Some((file, from_entry(&std::fs::read_to_string(f.path()).ok()?)?))
        })
        .collect();
    found.sort_by_key(|(_, l)| l.name.to_lowercase());
    found
}

/// Whether the command's program is there to run: on PATH, or a file at its path.
pub fn runnable(command: &str) -> bool {
    let Some(program) = command.split_whitespace().next() else {
        return false;
    };
    if program.contains('/') {
        return Path::new(&expand_home(program)).is_file();
    }
    command.contains(RESERVED) || subline_desktop::on_path(program)
}

fn expand_home(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", std::env::var("HOME").unwrap_or_default()),
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_commands_stay_as_typed() {
        assert_eq!(
            exec_of("  foot   --app-id=x shpool attach main "),
            "foot --app-id=x shpool attach main"
        );
        assert_eq!(exec_of("htop"), "htop");
        assert_eq!(exec_of("echo 100%"), "echo 100%%");
        assert_eq!(command_of(&exec_of("echo 100%")), "echo 100%");
    }

    #[test]
    fn shell_commands_go_through_sh() {
        for command in [
            "cd ~/src && foot",
            "echo \"$HOME\" | wl-copy",
            "a `b` c\\d",
            "a; b",
        ] {
            let exec = exec_of(command);
            assert!(exec.starts_with("sh -c \""), "{exec}");
            assert_eq!(command_of(&exec), command);
        }
        assert_eq!(exec_of("echo \"$HOME\""), "sh -c \"echo \\\"\\$HOME\\\"\"");
    }

    #[test]
    fn an_entry_round_trips_and_others_are_not_ours() {
        let l = Launcher {
            name: "foot 터미널".into(),
            command: "cd ~ && foot".into(),
            icon: "foot".into(),
            terminal: false,
        };
        let text = to_entry(&l, None);
        assert!(text.contains("Exec=sh -c \"cd ~ && foot\"\n"), "{text}");
        assert_eq!(from_entry(&text), Some(l));
        let t = Launcher {
            name: "top".into(),
            command: "htop".into(),
            icon: String::new(),
            terminal: true,
        };
        assert_eq!(from_entry(&to_entry(&t, None)), Some(t));
        assert_eq!(
            from_entry("[Desktop Entry]\nType=Application\nName=A\nExec=a\n"),
            None
        );
        let backslash = Launcher {
            command: "printf 'a\\nb'".into(),
            ..Launcher::default()
        };
        assert!(
            to_entry(&backslash, None).contains("\\\\\\\\n"),
            "the quote's backslash, escaped in the file"
        );
        assert_eq!(
            from_entry(&to_entry(&backslash, None)).unwrap().command,
            backslash.command
        );
    }

    #[test]
    fn a_change_keeps_the_keys_not_written_here() {
        let old = "[Desktop Entry]\nType=Application\nName=Old\nName[ko]=옛\nExec=old\nStartupWMClass=foot-x\nComment=c\nX-Subline-Own=true\n\n[Desktop Action new]\nName=New\nExec=old --new\n";
        let l = Launcher {
            name: "New name".into(),
            command: "foot".into(),
            ..Default::default()
        };
        let text = to_entry(&l, Some(old));
        assert_eq!(
            text,
            "[Desktop Entry]\nType=Application\nName=New name\nExec=foot\nStartupWMClass=foot-x\nComment=c\nX-Subline-Own=true\n\n[Desktop Action new]\nName=New\nExec=old --new\n"
        );
        assert_eq!(from_entry(&text), Some(l));
    }

    #[test]
    fn file_names() {
        assert_eq!(
            file_name("Foot (shpool)", |_| false),
            "own-foot-shpool.desktop"
        );
        assert_eq!(file_name("터미널", |_| false), "own-app.desktop");
        assert_eq!(
            file_name("htop", |f| f == "own-htop.desktop"),
            "own-htop-2.desktop"
        );
    }

    #[test]
    fn listed_from_the_folder() {
        let dir = std::env::temp_dir().join(format!("subline-launchers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let b = Launcher {
            name: "B".into(),
            command: "b".into(),
            ..Default::default()
        };
        let a = Launcher {
            name: "a".into(),
            command: "a".into(),
            ..Default::default()
        };
        std::fs::write(dir.join("own-b.desktop"), to_entry(&b, None)).unwrap();
        std::fs::write(dir.join("own-a.desktop"), to_entry(&a, None)).unwrap();
        std::fs::write(
            dir.join("other.desktop"),
            "[Desktop Entry]\nType=Application\nName=O\nExec=o\n",
        )
        .unwrap();
        assert_eq!(
            list(&dir),
            [
                ("own-a.desktop".to_owned(), a),
                ("own-b.desktop".to_owned(), b)
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
