//! `[[home.categories]]`: home's grid in groups the person names, each with its apps in the order
//! written, and filling them from the apps' own `Categories=` when asked.

use std::collections::BTreeMap;

use subline_i18n::tr;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Category {
    pub name: String,
    /// Desktop file ids, in the order home shows them.
    pub apps: Vec<String>,
}

/// `[home] categories` as written: tables with a `name` and an `apps` list of desktop file ids.
pub fn read(value: &toml::Value, warnings: &mut Vec<String>) -> Vec<Category> {
    let Some(list) = value.as_array() else {
        warnings.push(tr!("warning-categories"));
        return Vec::new();
    };
    let mut categories = Vec::new();
    for entry in list {
        let Some(table) = entry
            .as_table()
            .filter(|t| t.keys().all(|k| k == "name" || k == "apps"))
        else {
            warnings.push(tr!("warning-categories"));
            continue;
        };
        let name = table
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let apps = match table.get("apps") {
            None => Some(Vec::new()),
            Some(v) => v.as_array().and_then(|a| {
                a.iter()
                    .map(|id| id.as_str().map(str::trim))
                    .collect::<Option<Vec<_>>>()
            }),
        };
        let (Some(name), Some(listed)) = (name, apps) else {
            warnings.push(tr!("warning-categories"));
            continue;
        };
        let mut apps: Vec<String> = Vec::new();
        for id in listed.into_iter().filter(|id| !id.is_empty()) {
            if !apps.iter().any(|a| a.eq_ignore_ascii_case(id)) {
                apps.push(id.to_owned());
            }
        }
        categories.push(Category {
            name: name.to_owned(),
            apps,
        });
    }
    categories
}

/// `text` with `[[home.categories]]` set to `categories`, or taken out (and `[home]` once empty)
/// for none.
pub fn edit(text: &str, categories: &[Category]) -> Result<String, String> {
    let mut doc = crate::document(text)?;
    if categories.is_empty() {
        crate::remove_in(&mut doc, "home", &["categories"]);
        return Ok(doc.to_string());
    }
    let mut tables = toml_edit::ArrayOfTables::new();
    for category in categories {
        let mut table = toml_edit::Table::new();
        table.insert("name", toml_edit::value(category.name.as_str()));
        let apps: toml_edit::Array = category.apps.iter().map(String::as_str).collect();
        table.insert("apps", toml_edit::value(apps));
        tables.push(table);
    }
    let home = crate::section_mut(&mut doc, "home")?;
    home.insert("categories", toml_edit::Item::ArrayOfTables(tables));
    Ok(doc.to_string())
}

/// The freedesktop main categories that fill home's, in the order new ones are added; `Audio`
/// and `Video` are `AudioVideo`'s.
pub const MAIN: [&str; 11] = [
    "Network",
    "Office",
    "Development",
    "Graphics",
    "AudioVideo",
    "Game",
    "Education",
    "Science",
    "Utility",
    "System",
    "Settings",
];

/// A main category's name in home, in the language shown.
pub fn main_name(main: &str) -> String {
    match main {
        "Network" => tr!("category-network"),
        "Office" => tr!("category-office"),
        "Development" => tr!("category-development"),
        "Graphics" => tr!("category-graphics"),
        "AudioVideo" => tr!("category-audio-video"),
        "Game" => tr!("category-game"),
        "Education" => tr!("category-education"),
        "Science" => tr!("category-science"),
        "Utility" => tr!("category-utility"),
        "System" => tr!("category-system"),
        _ => tr!("category-settings"),
    }
}

/// An app as filling sees it: its desktop file id, its name and its `Categories=`.
pub struct Listed<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub categories: &'a [String],
}

/// `categories` with the apps in none of them put in every main category they name: into the
/// category of that name if there is one, else a new one added at the end in `MAIN`'s order.
/// Those added go at a category's end, by name among themselves; what was written stays. Apps
/// naming no main category stay out. How many apps were placed.
pub fn fill(
    categories: &[Category],
    apps: &[Listed],
    names: impl Fn(&str) -> String,
) -> (Vec<Category>, usize) {
    let mut out = categories.to_vec();
    let placed = |id: &str| {
        categories
            .iter()
            .any(|c| c.apps.iter().any(|a| a.eq_ignore_ascii_case(id)))
    };
    let mut order: Vec<&Listed> = apps.iter().filter(|a| !placed(a.id)).collect();
    order.sort_by_cached_key(|a| (a.name.to_lowercase(), a.id.to_owned()));
    let mut new: BTreeMap<usize, Category> = BTreeMap::new();
    let mut count = 0;
    for app in order {
        let mains: Vec<usize> = (0..MAIN.len())
            .filter(|&m| {
                app.categories.iter().any(|c| {
                    c == MAIN[m] || (MAIN[m] == "AudioVideo" && (c == "Audio" || c == "Video"))
                })
            })
            .collect();
        if mains.is_empty() {
            continue;
        }
        count += 1;
        for m in mains {
            let name = names(MAIN[m]);
            let category = match out.iter().position(|c| c.name == name) {
                Some(at) => &mut out[at],
                None => new.entry(m).or_insert_with(|| Category {
                    name,
                    apps: Vec::new(),
                }),
            };
            if !category.apps.iter().any(|a| a.eq_ignore_ascii_case(app.id)) {
                category.apps.push(app.id.to_owned());
            }
        }
    }
    out.extend(new.into_values());
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(name: &str, apps: &[&str]) -> Category {
        Category {
            name: name.into(),
            apps: apps.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn categories_are_read_and_written() {
        let text = "[home]\nfrequent = false\n\n[[home.categories]]\nname = \" 개발 \"\napps = [\"code.desktop\", \"Code.desktop\", \"zed.desktop\"]\n\n[[home.categories]]\nname = \"빈 것\"\n\n[[home.categories]]\nname = \"\"\napps = []\n\n[[home.categories]]\nname = \"x\"\napps = [1]\n\n[[home.categories]]\nname = \"y\"\nother = 1\n";
        let (settings, warnings) = crate::Settings::parse(text);
        let want = [
            cat("개발", &["code.desktop", "zed.desktop"]),
            cat("빈 것", &[]),
        ];
        assert_eq!(settings.home_categories, want);
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        let inline = "[home]\ncategories = [{ name = \"a\", apps = [\"b\"] }]\n";
        assert_eq!(
            crate::Settings::parse(inline).0.home_categories,
            [cat("a", &["b"])]
        );
        let out = edit("version = 1\n[home]\nfrequent = false\n", &want).unwrap();
        assert_eq!(
            crate::Settings::parse(&out).0.home_categories,
            want,
            "{out}"
        );
        assert!(
            out.contains("frequent = false") && out.contains("[[home.categories]]"),
            "{out}"
        );
        assert_eq!(
            edit(&out, &[]).unwrap(),
            "version = 1\n[home]\nfrequent = false\n"
        );
        assert_eq!(
            edit("version = 1\n[[home.categories]]\nname = \"a\"\n", &[]).unwrap(),
            "version = 1\n"
        );
    }

    #[test]
    fn filling_places_only_apps_in_no_category_and_keeps_what_was_written() {
        let dev = [
            "Utility".to_string(),
            "TextEditor".into(),
            "Development".into(),
        ];
        let media = ["Audio".to_string(), "Video".into(), "AudioVideo".into()];
        let none = ["GTK".to_string()];
        let util = ["Utility".to_string()];
        let apps = [
            Listed {
                id: "zed.desktop",
                name: "Zed",
                categories: &dev,
            },
            Listed {
                id: "code.desktop",
                name: "Visual Studio Code",
                categories: &dev,
            },
            Listed {
                id: "mpv.desktop",
                name: "mpv",
                categories: &media,
            },
            Listed {
                id: "pwa.desktop",
                name: "Outlook",
                categories: &none,
            },
            Listed {
                id: "vim.desktop",
                name: "Vim",
                categories: &util,
            },
            Listed {
                id: "Calc.desktop",
                name: "Calculator",
                categories: &util,
            },
        ];
        let mine = [
            cat("Utility", &["vim.desktop", "gone.desktop"]),
            cat("편집", &["calc.desktop"]),
        ];
        let (out, placed) = fill(&mine, &apps, |m| m.to_owned());
        assert_eq!(placed, 3);
        assert_eq!(
            out,
            [
                cat(
                    "Utility",
                    &["vim.desktop", "gone.desktop", "code.desktop", "zed.desktop"]
                ),
                cat("편집", &["calc.desktop"]),
                cat("Development", &["code.desktop", "zed.desktop"]),
                cat("AudioVideo", &["mpv.desktop"])
            ]
        );
        assert_eq!(
            fill(&out, &apps, |m| m.to_owned()),
            (out.clone(), 0),
            "filling again adds nothing"
        );
    }
}
