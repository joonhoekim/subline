//! Whether the first Bluetooth adapter's radio is on (not blocked by rfkill) and whether a device
//! is connected to it (an ACL link shows as `hciN:handle`).

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bluetooth {
    pub on: bool,
    pub connected: bool,
}

impl Bluetooth {
    fn adapter(root: &Root) -> Option<String> {
        root.entries("/sys/class/bluetooth")
            .into_iter()
            .find(|n| n.starts_with("hci") && !n.contains(':'))
    }
}

impl Sampler for Bluetooth {
    fn probe(root: &Root) -> Availability {
        Self::adapter(root).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let adapter = Self::adapter(root)?;
        let dir = format!("/sys/class/bluetooth/{adapter}");
        let on = root
            .entries(&dir)
            .iter()
            .filter(|n| n.starts_with("rfkill"))
            .all(|n| {
                ["soft", "hard"].iter().all(|k| {
                    root.value(format!("{dir}/{n}/{k}"))
                        .is_none_or(|v| v == "0")
                })
            });
        let connected = root
            .entries("/sys/class/bluetooth")
            .iter()
            .any(|n| n.starts_with(&format!("{adapter}:")));
        Some(Bluetooth { on, connected })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn radio_and_links() {
        let tree = Tree::new();
        assert_eq!(Bluetooth::sample(&tree.root(), None, Instant::now()), None);
        tree.file("/sys/class/bluetooth/hci0/rfkill0/soft", "0\n")
            .file("/sys/class/bluetooth/hci0/rfkill0/hard", "0\n");
        let root = tree.root();
        assert_eq!(Bluetooth::probe(&root), Availability::Available);
        assert_eq!(
            Bluetooth::sample(&root, None, Instant::now()),
            Some(Bluetooth {
                on: true,
                connected: false
            })
        );
        tree.dir("/sys/class/bluetooth/hci0:256");
        assert_eq!(
            Bluetooth::sample(&root, None, Instant::now()),
            Some(Bluetooth {
                on: true,
                connected: true
            })
        );
        tree.file("/sys/class/bluetooth/hci0/rfkill0/soft", "1\n");
        assert!(!Bluetooth::sample(&root, None, Instant::now()).unwrap().on);
    }
}
