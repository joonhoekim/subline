//! Which windows are picture in picture: the browsers' own windows by built-in rules, and the
//! rules of `[pip] rules`, each an app_id and a title matched as globs.

use subline_i18n::tr;

/// A window is picture in picture when it matches every field given: a whole-text glob (`*`
/// any text, `?` any one character), without case. A field left out matches anything; `""`
/// only nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rule {
    pub app_id: Option<String>,
    pub title: Option<String>,
}

impl Rule {
    pub fn new(app_id: Option<&str>, title: Option<&str>) -> Self {
        Self {
            app_id: app_id.map(str::to_owned),
            title: title.map(str::to_owned),
        }
    }

    pub fn matches(&self, app_id: &str, title: &str) -> bool {
        (self.app_id.is_some() || self.title.is_some())
            && self.app_id.as_deref().is_none_or(|p| glob(p, app_id))
            && self.title.as_deref().is_none_or(|p| glob(p, title))
    }
}

/// Chromium's (and Chrome's, Edge's, Brave's) video window has no app_id; Firefox's has its
/// main window's. Their titles follow the browser's language.
pub fn builtin() -> Vec<Rule> {
    let chromium = ["Picture in picture", "PIP 모드"].map(|t| Rule::new(Some(""), Some(t)));
    let firefox =
        ["Picture-in-Picture", "화면 속 화면"].map(|t| Rule::new(Some("*firefox*"), Some(t)));
    chromium.into_iter().chain(firefox).collect()
}

/// Whether a window of `app_id` and `title` is picture in picture by the built-in rules or `rules`.
pub fn picks(rules: &[Rule], app_id: &str, title: &str) -> bool {
    builtin()
        .iter()
        .chain(rules)
        .any(|r| r.matches(app_id, title))
}

/// `*` and `?` over the whole text, without case.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(&c) if c == '?' || c == t[ti] => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// `[pip] rules` as written: a list of tables with `app_id` and `title` strings.
pub fn read(value: &toml::Value, warnings: &mut Vec<String>) -> Vec<Rule> {
    let Some(list) = value.as_array() else {
        warnings.push(tr!("warning-pip-rules"));
        return Vec::new();
    };
    let mut rules = Vec::new();
    for entry in list {
        let Some(table) = entry.as_table() else {
            warnings.push(tr!("warning-pip-rules"));
            continue;
        };
        let field = |name: &str| {
            table
                .get(name)
                .map(|v| v.as_str().map(str::to_owned).ok_or(()))
        };
        match (field("app_id").transpose(), field("title").transpose()) {
            (Ok(app_id), Ok(title)) if table.keys().all(|k| k == "app_id" || k == "title") => {
                let rule = Rule { app_id, title };
                if rule.app_id.is_none() && rule.title.is_none() {
                    warnings.push(tr!("warning-pip-rule-empty"));
                } else if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
            _ => warnings.push(tr!("warning-pip-rules")),
        }
    }
    rules
}

/// `text` with `[pip] rules` set to `rules`, or taken out (and the section once empty) for none.
pub fn edit(text: &str, rules: &[Rule]) -> Result<String, String> {
    let mut doc = crate::document(text)?;
    if rules.is_empty() {
        crate::remove_in(&mut doc, "pip", &["rules"]);
        return Ok(doc.to_string());
    }
    let mut array = toml_edit::Array::new();
    for rule in rules {
        let mut table = toml_edit::InlineTable::new();
        if let Some(app_id) = &rule.app_id {
            table.insert("app_id", app_id.as_str().into());
        }
        if let Some(title) = &rule.title {
            table.insert("title", title.as_str().into());
        }
        array.push(table);
    }
    let pip = crate::section_mut(&mut doc, "pip")?;
    pip.insert("rules", toml_edit::value(array));
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_the_whole_text_without_case() {
        assert!(glob("*firefox*", "org.mozilla.Firefox"));
        assert!(glob("*firefox*", "firefox-esr"));
        assert!(!glob("*firefox*", "chromium"));
        assert!(glob("mpv", "MPV"));
        assert!(!glob("mpv", "mpv2"));
        assert!(glob("m?v", "mpv"));
        assert!(glob("*- mini", "film.mkv - mini"));
        assert!(glob("", ""));
        assert!(!glob("", "x"));
        assert!(glob("*", ""));
        assert!(glob("a*b*c", "aXbYbZc"));
        assert!(!glob("a*b*c", "aXbYbZ"));
    }

    #[test]
    fn the_browsers_windows_are_picked_out() {
        assert!(picks(&[], "", "Picture in picture"));
        assert!(picks(&[], "", "PIP 모드"));
        assert!(
            !picks(&[], "chromium", "Picture in picture"),
            "Chromium's has no app_id"
        );
        assert!(!picks(&[], "", "Some page - Chromium"));
        for app in ["firefox-esr", "firefox", "org.mozilla.firefox"] {
            assert!(picks(&[], app, "Picture-in-Picture"), "{app}");
            assert!(picks(&[], app, "화면 속 화면"), "{app}");
            assert!(!picks(&[], app, "Mozilla Firefox"), "{app}");
        }
        assert!(!picks(&[], "foot", "화면 속 화면"));
    }

    #[test]
    fn a_rule_of_ones_own_and_what_it_leaves_out() {
        let rules = [
            Rule::new(Some("mpv"), None),
            Rule::new(None, Some("* - mini")),
        ];
        assert!(picks(&rules, "mpv", "anything"));
        assert!(picks(&rules, "foot", "x - mini"));
        assert!(!picks(&rules, "foot", "x"));
        assert!(
            !Rule::default().matches("", ""),
            "a rule of nothing picks nothing"
        );
    }

    #[test]
    fn rules_are_read_and_written() {
        let text = "[pip]\nrules = [{ app_id = \"mpv\" }, { app_id = \"\", title = \"Mini*\" }, { app_id = \"mpv\" }, {}, { title = 3 }, \"x\", { app = \"y\" }]\n";
        let (settings, warnings) = crate::Settings::parse(text);
        assert_eq!(
            settings.pip_rules,
            [
                Rule::new(Some("mpv"), None),
                Rule::new(Some(""), Some("Mini*"))
            ],
            "one of the same twice"
        );
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        let out = edit("version = 1\n", &settings.pip_rules).unwrap();
        assert_eq!(
            crate::Settings::parse(&out).0.pip_rules,
            settings.pip_rules,
            "{out}"
        );
        assert_eq!(edit(&out, &[]).unwrap(), "version = 1\n");
        let (_, warnings) = crate::Settings::parse("[pip]\nrules = 1\n");
        assert_eq!(warnings.len(), 1);
    }
}
