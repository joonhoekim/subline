//! `[home] commands`: one's own commands in home's palette (`>`), each a name and a shell
//! command, run in a terminal or not.

use subline_i18n::tr;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Command {
    pub name: String,
    pub run: String,
    pub terminal: bool,
}

/// `[home] commands` as written: a list of tables with `name` and `run` strings and an optional
/// `terminal` flag.
pub fn read(value: &toml::Value, warnings: &mut Vec<String>) -> Vec<Command> {
    let Some(list) = value.as_array() else {
        warnings.push(tr!("warning-commands"));
        return Vec::new();
    };
    let mut commands = Vec::new();
    for entry in list {
        let Some(table) = entry.as_table() else {
            warnings.push(tr!("warning-commands"));
            continue;
        };
        let text = |name: &str| {
            table
                .get(name)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let terminal = table.get("terminal").map(|v| v.as_bool());
        match (text("name"), text("run"), terminal) {
            (Some(name), Some(run), None | Some(Some(_)))
                if table
                    .keys()
                    .all(|k| ["name", "run", "terminal"].contains(&k.as_str())) =>
            {
                commands.push(Command {
                    name,
                    run,
                    terminal: terminal.flatten().unwrap_or(false),
                });
            }
            _ => warnings.push(tr!("warning-commands")),
        }
    }
    commands
}

/// `text` with `[home] commands` set to `commands`, or taken out (and the section once empty)
/// for none.
pub fn edit(text: &str, commands: &[Command]) -> Result<String, String> {
    let mut doc = crate::document(text)?;
    if commands.is_empty() {
        crate::remove_in(&mut doc, "home", &["commands"]);
        return Ok(doc.to_string());
    }
    let mut array = toml_edit::Array::new();
    for command in commands {
        let mut table = toml_edit::InlineTable::new();
        table.insert("name", command.name.as_str().into());
        table.insert("run", command.run.as_str().into());
        if command.terminal {
            table.insert("terminal", true.into());
        }
        array.push(table);
    }
    let home = crate::section_mut(&mut doc, "home")?;
    home.insert("commands", toml_edit::value(array));
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_and_written() {
        let text = "[home]\ncommands = [{ name = \"NAS\", run = \"ssh nas\", terminal = true }, { name = \" Edit \", run = \"gnome-text-editor\" }, { name = \"\", run = \"x\" }, { name = \"y\" }, { name = \"z\", run = \"z\", terminal = 1 }, 3]\n";
        let (settings, warnings) = crate::Settings::parse(text);
        let want = [
            Command {
                name: "NAS".into(),
                run: "ssh nas".into(),
                terminal: true,
            },
            Command {
                name: "Edit".into(),
                run: "gnome-text-editor".into(),
                terminal: false,
            },
        ];
        assert_eq!(settings.commands, want);
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        let out = edit(
            "version = 1\n[home]\nfrequent = false\n",
            &settings.commands,
        )
        .unwrap();
        assert_eq!(crate::Settings::parse(&out).0.commands, want, "{out}");
        assert!(out.contains("frequent = false"), "the rest stays");
        assert_eq!(
            edit(
                "version = 1\n[home]\ncommands = [{ name = \"a\", run = \"a\" }]\n",
                &[]
            )
            .unwrap(),
            "version = 1\n"
        );
    }
}
