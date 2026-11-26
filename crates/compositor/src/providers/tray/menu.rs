//! com.canonical.dbusmenu's layout: (ia{sv}av), its children the same in variants.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Toggle {
    #[default]
    None,
    Check(bool),
    Radio(bool),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    pub toggle: Toggle,
    pub icon: Option<String>,
    pub submenu: bool,
    /// The visible ones only.
    pub children: Vec<Node>,
}

impl Node {
    /// The submenu down `path` of ids, as far as it goes.
    pub fn down(&self, path: &[i32]) -> (&Node, usize) {
        let mut node = self;
        let mut depth = 0;
        for id in path {
            match node.children.iter().find(|c| c.id == *id && c.submenu) {
                Some(child) => {
                    node = child;
                    depth += 1;
                }
                None => break,
            }
        }
        (node, depth)
    }
}

/// `_` marks the access key; `__` is an underscore.
pub fn label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                chars.next();
                out.push('_');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn text(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_owned))
}

fn flag(props: &HashMap<String, OwnedValue>, key: &str, default: bool) -> bool {
    props
        .get(key)
        .and_then(|v| v.downcast_ref::<bool>().ok())
        .unwrap_or(default)
}

/// One node from its id, properties and children; None if it is not to be shown.
pub fn node(id: i32, props: &HashMap<String, OwnedValue>, children: Vec<Node>) -> Option<Node> {
    if !flag(props, "visible", true) {
        return None;
    }
    let state = props
        .get("toggle-state")
        .and_then(|v| v.downcast_ref::<i32>().ok())
        .unwrap_or(0)
        == 1;
    let toggle = match text(props, "toggle-type").as_deref() {
        Some("checkmark") => Toggle::Check(state),
        Some("radio") => Toggle::Radio(state),
        _ => Toggle::None,
    };
    let submenu =
        text(props, "children-display").as_deref() == Some("submenu") || !children.is_empty();
    Some(Node {
        id,
        label: label(&text(props, "label").unwrap_or_default()),
        enabled: flag(props, "enabled", true),
        separator: text(props, "type").as_deref() == Some("separator"),
        toggle,
        icon: text(props, "icon-name").filter(|s| !s.is_empty()),
        submenu,
        children,
    })
}

/// GetLayout's root, its children in variants.
pub fn layout(
    id: i32,
    props: &HashMap<String, OwnedValue>,
    children: &[OwnedValue],
) -> Option<Node> {
    node(
        id,
        props,
        children.iter().filter_map(|c| parse(c)).collect(),
    )
}

/// A layout's structure, in a variant or not.
pub fn parse(mut value: &Value) -> Option<Node> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    let Value::Structure(s) = value else {
        return None;
    };
    let [id, props, children] = s.fields() else {
        return None;
    };
    let id = id.downcast_ref::<i32>().ok()?;
    let props = HashMap::<String, OwnedValue>::try_from(props.try_clone().ok()?).ok()?;
    let Value::Array(children) = children else {
        return None;
    };
    let children = children.iter().filter_map(parse).collect();
    node(id, &props, children)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::StructureBuilder;

    fn entry(
        id: i32,
        props: Vec<(&str, Value<'static>)>,
        children: Vec<Value<'static>>,
    ) -> Value<'static> {
        let props: HashMap<String, Value> =
            props.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        let children: Vec<Value> = children
            .into_iter()
            .map(|c| Value::Value(Box::new(c)))
            .collect();
        let array = zbus::zvariant::Array::from(children);
        Value::Structure(
            StructureBuilder::new()
                .add_field(id)
                .add_field(props)
                .append_field(Value::Array(array))
                .build()
                .unwrap(),
        )
    }

    #[test]
    fn access_keys_are_dropped() {
        assert_eq!(label("_Quit"), "Quit");
        assert_eq!(label("snake__case"), "snake_case");
        assert_eq!(label("plain"), "plain");
    }

    #[test]
    fn a_layout_becomes_rows() {
        let layout = entry(
            0,
            vec![("children-display", Value::from("submenu"))],
            vec![
                entry(
                    1,
                    vec![
                        ("label", Value::from("_Open")),
                        ("icon-name", Value::from("document-open")),
                    ],
                    vec![],
                ),
                entry(2, vec![("type", Value::from("separator"))], vec![]),
                entry(
                    3,
                    vec![
                        ("label", Value::from("Wi-Fi")),
                        ("toggle-type", Value::from("checkmark")),
                        ("toggle-state", Value::from(1)),
                    ],
                    vec![],
                ),
                entry(
                    4,
                    vec![
                        ("label", Value::from("Hidden")),
                        ("visible", Value::from(false)),
                    ],
                    vec![],
                ),
                entry(
                    5,
                    vec![
                        ("label", Value::from("More")),
                        ("children-display", Value::from("submenu")),
                    ],
                    vec![entry(
                        6,
                        vec![
                            ("label", Value::from("Off")),
                            ("enabled", Value::from(false)),
                            ("toggle-type", Value::from("radio")),
                        ],
                        vec![],
                    )],
                ),
            ],
        );
        let root = parse(&layout).unwrap();
        let rows: Vec<_> = root
            .children
            .iter()
            .map(|c| (c.id, c.label.as_str()))
            .collect();
        assert_eq!(
            rows,
            [(1, "Open"), (2, ""), (3, "Wi-Fi"), (5, "More")],
            "the hidden one left out"
        );
        assert_eq!(root.children[0].icon.as_deref(), Some("document-open"));
        assert!(root.children[1].separator);
        assert_eq!(root.children[2].toggle, Toggle::Check(true));
        assert!(!root.children[0].submenu);
        let more = &root.children[3];
        assert!(more.submenu);
        assert_eq!(more.children[0].toggle, Toggle::Radio(false));
        assert!(!more.children[0].enabled);
        assert_eq!(root.down(&[5]).1, 1);
        assert_eq!(root.down(&[5, 6]).1, 1, "not a submenu: as far as it goes");
        assert_eq!(root.down(&[9]).1, 0);
    }
}
