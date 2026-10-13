//! Network traffic per interface from /proc/net/dev, and whether each is up and wireless.

use std::time::Instant;

use crate::{Availability, Root, Sampler, rate};

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub at: Instant,
    /// Without loopback.
    pub interfaces: Vec<Interface>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Interface {
    pub name: String,
    pub received: u64,
    pub sent: u64,
    /// Bytes a second since the previous sample.
    pub receive_rate: Option<f64>,
    pub send_rate: Option<f64>,
    /// operstate "up".
    pub up: bool,
    pub wireless: bool,
}

impl Network {
    /// A wireless interface is up (associated).
    pub fn wifi_up(&self) -> bool {
        self.interfaces.iter().any(|i| i.wireless && i.up)
    }
}

/// (name, received, sent) per interface.
pub fn parse(dev: &str) -> Vec<(String, u64, u64)> {
    dev.lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let n: Vec<u64> = rest.split_whitespace().map(|w| w.parse().unwrap_or(0)).collect();
            Some((name.trim().to_owned(), *n.first()?, *n.get(8)?))
        })
        .collect()
}

impl Sampler for Network {
    fn probe(root: &Root) -> Availability {
        root.read("/proc/net/dev").is_some().into()
    }

    fn sample(root: &Root, prev: Option<&Self>, at: Instant) -> Option<Self> {
        let seconds = prev.map_or(0.0, |p| at.saturating_duration_since(p.at).as_secs_f64());
        let interfaces = parse(&root.read("/proc/net/dev")?)
            .into_iter()
            .filter(|(name, _, _)| name != "lo")
            .map(|(name, received, sent)| {
                let before = prev.and_then(|p| p.interfaces.iter().find(|i| i.name == name));
                let sys = format!("/sys/class/net/{name}");
                Interface {
                    receive_rate: rate(received, before.map(|i| i.received), seconds),
                    send_rate: rate(sent, before.map(|i| i.sent), seconds),
                    up: root.value(format!("{sys}/operstate")).is_some_and(|s| s == "up"),
                    wireless: name.starts_with("wl") || root.path(format!("{sys}/wireless")).exists() || root.path(format!("{sys}/phy80211")).exists(),
                    name,
                    received,
                    sent,
                }
            })
            .collect();
        Some(Network { at, interfaces })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::fixture::Tree;

    const DEV: &str = "Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 320030035 2525358    0    0    0     0          0         0 320030035 2525358    0    0    0     0       0          0
 wlan0: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0
  usb0:       0       0    0    0    0     0          0         0        0       0    0    0    0     0       0          0
";

    #[test]
    fn interfaces_with_rates() {
        let tree = Tree::new();
        tree.file("/proc/net/dev", DEV).file("/sys/class/net/wlan0/operstate", "up\n").file("/sys/class/net/usb0/operstate", "down\n");
        let root = tree.root();
        let at = Instant::now();
        let first = Network::sample(&root, None, at).unwrap();
        assert_eq!(first.interfaces.len(), 2);
        let wlan = &first.interfaces[0];
        assert_eq!((wlan.name.as_str(), wlan.received, wlan.sent, wlan.up, wlan.wireless), ("wlan0", 1000, 2000, true, true));
        assert!(!first.interfaces[1].up && !first.interfaces[1].wireless);
        assert!(first.wifi_up());

        tree.file("/proc/net/dev", &DEV.replace("wlan0: 1000", "wlan0: 3000"));
        let next = Network::sample(&root, Some(&first), at + Duration::from_millis(500)).unwrap();
        assert_eq!(next.interfaces[0].receive_rate, Some(4000.0));
        assert_eq!(next.interfaces[0].send_rate, Some(0.0));
    }

    #[test]
    fn wireless_by_sysfs_whatever_the_name() {
        let tree = Tree::new();
        tree.file("/proc/net/dev", "x: 1 0 0 0 0 0 0 0 1 0 0 0 0 0 0 0\n").file("/sys/class/net/x/operstate", "up").dir("/sys/class/net/x/wireless");
        assert!(Network::sample(&tree.root(), None, Instant::now()).unwrap().wifi_up());
    }
}
