//! The radios rfkill knows (`/sys/class/rfkill`): each one's kind and whether software or a
//! switch blocks it. Airplane mode is every radio blocked by software.

use crate::Root;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radio {
    /// `wlan`, `bluetooth`, `wwan`, …
    pub kind: String,
    pub soft: bool,
    pub hard: bool,
}

pub fn radios(root: &Root) -> Vec<Radio> {
    root.entries("/sys/class/rfkill")
        .into_iter()
        .filter(|n| n.starts_with("rfkill"))
        .filter_map(|n| {
            let dir = format!("/sys/class/rfkill/{n}");
            Some(Radio {
                kind: root.value(format!("{dir}/type"))?,
                soft: root.value(format!("{dir}/soft")).is_some_and(|v| v == "1"),
                hard: root.value(format!("{dir}/hard")).is_some_and(|v| v == "1"),
            })
        })
        .collect()
}

/// None without radios.
pub fn airplane(root: &Root) -> Option<bool> {
    let radios = radios(root);
    (!radios.is_empty()).then(|| radios.iter().all(|r| r.soft))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn every_radio_blocked_is_airplane_mode() {
        let tree = Tree::new();
        assert_eq!(airplane(&tree.root()), None, "no radios");
        tree.file("/sys/class/rfkill/rfkill0/type", "wlan\n")
            .file("/sys/class/rfkill/rfkill0/soft", "1\n")
            .file("/sys/class/rfkill/rfkill0/hard", "0\n");
        tree.file("/sys/class/rfkill/rfkill1/type", "bluetooth\n")
            .file("/sys/class/rfkill/rfkill1/soft", "0\n")
            .file("/sys/class/rfkill/rfkill1/hard", "0\n");
        let root = tree.root();
        assert_eq!(
            radios(&root)
                .iter()
                .map(|r| r.kind.as_str())
                .collect::<Vec<_>>(),
            ["wlan", "bluetooth"]
        );
        assert_eq!(airplane(&root), Some(false));
        tree.file("/sys/class/rfkill/rfkill1/soft", "1\n");
        assert_eq!(airplane(&root), Some(true));
    }
}
