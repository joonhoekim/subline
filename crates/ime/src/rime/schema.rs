//! The schemas that are offered, and the changes made to a compiled one before it is used.

pub struct Schema {
    pub id: &'static str,
    /// Reads where a key is and not what the layout has there.
    pub by_position: bool,
    /// What it is tried with, and a candidate that has to come of it: one that only comes when
    /// the conversion to the characters of the place works too, where there is one.
    pub keys: &'static str,
    pub gives: &'static str,
    /// How often a key that is no vowel may come in a row. In Cantonese the sixth syllable that is
    /// an initial alone takes the engine several times as long as the fifth.
    pub initials: usize,
}

/// How often any key may come in a row.
pub const RUN: usize = 20;

#[rustfmt::skip]
pub const SCHEMAS: [Schema; 5] = [
    Schema { id: "luna_pinyin_simp", by_position: false, keys: "zhongguo", gives: "中国", initials: RUN },
    Schema { id: "luna_pinyin_tw", by_position: false, keys: "limian", gives: "裡面", initials: RUN },
    Schema { id: "bopomofo_tw", by_position: true, keys: "xu3au04", gives: "裡面", initials: RUN },
    Schema { id: "cangjie5", by_position: true, keys: "onf", gives: "你", initials: RUN },
    Schema { id: "jyut6ping3", by_position: false, keys: "neihou", gives: "你好", initials: 5 },
];

/// Rows on a page: as many as there are digits to pick them with.
pub const PAGE: usize = 9;

/// The twin of a schema that shares its tables and learns nothing.
pub fn private(id: &str) -> String {
    format!("{id}_private")
}

/// rime's own configuration, without the keys that open its menu of schemas.
pub const DEFAULT: &str = "config_version: \"1\"\nschema_list: []\nswitcher:\n  hotkeys: []\n";

/// A compiled schema with pages of nine, and as its private twin unless it `learns`. None when it
/// does not look as librime writes them: then nothing says that the twin would keep quiet.
pub fn adapt(compiled: &str, id: &str, learns: bool) -> Option<String> {
    let mut out = String::with_capacity(compiled.len() + 256);
    let (mut named, mut quiet) = (false, false);
    for line in compiled.lines() {
        if line.starts_with("  page_size:") {
            out += &format!("  page_size: {PAGE}");
        } else if !learns && line.starts_with("  schema_id:") {
            out += &format!("  schema_id: {}", private(id));
            named = true;
        } else if !learns && line.starts_with("  enable_user_dict:") {
            continue;
        } else if !learns && line.starts_with("  dictionary:") {
            // Every translator that has a dictionary has a place of its own to learn in.
            out += line;
            out += "\n  enable_user_dict: false";
            quiet = true;
        } else {
            out += line;
        }
        out.push('\n');
    }
    (learns || named && quiet).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPILED: &str = "menu:\n  page_size: 5\nschema:\n  schema_id: x\ncangjie5:\n  \
                            dictionary: cangjie5\n  enable_user_dict: true\ntranslator:\n  \
                            dictionary: x\n  prism: x\n";

    #[test]
    fn the_private_twin_learns_nowhere() {
        assert_eq!(
            adapt(COMPILED, "x", false).unwrap(),
            "menu:\n  page_size: 9\nschema:\n  schema_id: x_private\ncangjie5:\n  \
             dictionary: cangjie5\n  enable_user_dict: false\ntranslator:\n  \
             dictionary: x\n  enable_user_dict: false\n  prism: x\n"
        );
        assert_eq!(
            adapt(COMPILED, "x", true).unwrap(),
            COMPILED.replace("size: 5", "size: 9")
        );
    }

    #[test]
    fn a_schema_written_another_way_is_refused_rather_than_let_learn() {
        assert_eq!(
            adapt(
                "translator: {dictionary: x}\nschema: {schema_id: x}\n",
                "x",
                false
            ),
            None
        );
    }
}
