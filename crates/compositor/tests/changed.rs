//! tools/test-changed.toml, which says what a changed path runs, against the tree: every test
//! file it names is there, every one there is named, every path it names is there.

use std::{collections::BTreeSet, fs, path::Path};

#[test]
fn the_table_of_changed_paths_names_what_is_there() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let table: toml::Table = fs::read_to_string(root.join("tools/test-changed.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let strings = |value: &toml::Value| -> Vec<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let rows = table["compositor"].as_array().unwrap();
    let mut named: Vec<String> = strings(&table["broad"]);
    let mut paths: Vec<String> = ["everything", "nothing"]
        .iter()
        .flat_map(|key| strings(&table[*key]))
        .collect();
    for row in rows {
        named.extend(strings(&row["tests"]));
        paths.extend(strings(&row["paths"]));
    }

    let files: BTreeSet<String> = fs::read_dir(root.join("crates/compositor/tests"))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".rs").map(str::to_owned)
        })
        .collect();
    let named: BTreeSet<String> = named.into_iter().collect();
    let unknown: Vec<_> = named.difference(&files).collect();
    assert!(unknown.is_empty(), "named but no test file: {unknown:?}");
    let left: Vec<_> = files.difference(&named).collect();
    assert!(
        left.is_empty(),
        "test files in no row nor `broad` of tools/test-changed.toml: {left:?}"
    );

    let missing: Vec<_> = paths
        .iter()
        .filter(|p| {
            let path = root.join(p.trim_end_matches('/'));
            if p.ends_with('/') {
                !path.is_dir()
            } else {
                !path.is_file()
            }
        })
        .collect();
    assert!(missing.is_empty(), "paths that are not there: {missing:?}");
}
