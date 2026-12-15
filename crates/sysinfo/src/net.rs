//! Network traffic per interface from /proc/net/dev, whether each is up and wireless, and a
//! wireless one's signal from /proc/net/wireless where the kernel has it.

use std::time::Instant;

use crate::{Availability, Root, Sampler, rate};

#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub at: Instant,
    /// The hardware's: what a bridge, a container or a tunnel carries goes through one of them and
    /// would count twice. All but loopback where none is (a container of its own).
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
    /// 0..100, as NetworkManager counts it.
    pub signal: Option<u8>,
}

impl Network {
    /// A wireless interface is up (associated).
    pub fn wifi_up(&self) -> bool {
        self.interfaces.iter().any(|i| i.wireless && i.up)
    }

    /// There is a wireless interface, up or not.
    pub fn wireless(&self) -> bool {
        self.interfaces.iter().any(|i| i.wireless)
    }

    /// The signal of the first wireless interface that is up.
    pub fn wifi_signal(&self) -> Option<u8> {
        self.interfaces.iter().find(|i| i.wireless && i.up)?.signal
    }
}

/// Signal per interface from /proc/net/wireless: the level in dBm where it is negative, else the
/// link quality out of 70.
pub(crate) fn parse_wireless(text: &str) -> Vec<(String, u8)> {
    text.lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let n: Vec<f64> = rest
                .split_whitespace()
                .skip(1)
                .take(2)
                .map(|w| w.trim_end_matches('.').parse().ok())
                .collect::<Option<_>>()?;
            let (link, level) = (*n.first()?, *n.get(1)?);
            let percent = if level < 0.0 {
                2.0 * (level + 100.0)
            } else {
                link * 100.0 / 70.0
            };
            Some((
                name.trim().to_owned(),
                percent.clamp(0.0, 100.0).round() as u8,
            ))
        })
        .collect()
}

/// (name, received, sent) per interface.
pub fn parse(dev: &str) -> Vec<(String, u64, u64)> {
    dev.lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let n: Vec<u64> = rest
                .split_whitespace()
                .map(|w| w.parse().unwrap_or(0))
                .collect();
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
        let signals = root
            .read("/proc/net/wireless")
            .map(|t| parse_wireless(&t))
            .unwrap_or_default();
        let mut counted = parse(&root.read("/proc/net/dev")?);
        counted.retain(|(name, _, _)| name != "lo");
        let hardware = |name: &str| root.path(format!("/sys/class/net/{name}/device")).exists();
        if counted.iter().any(|(name, _, _)| hardware(name)) {
            counted.retain(|(name, _, _)| hardware(name));
        }
        let interfaces = counted
            .into_iter()
            .map(|(name, received, sent)| {
                let before = prev.and_then(|p| p.interfaces.iter().find(|i| i.name == name));
                let sys = format!("/sys/class/net/{name}");
                Interface {
                    receive_rate: rate(received, before.map(|i| i.received), seconds),
                    send_rate: rate(sent, before.map(|i| i.sent), seconds),
                    up: root
                        .value(format!("{sys}/operstate"))
                        .is_some_and(|s| s == "up"),
                    wireless: name.starts_with("wl")
                        || root.path(format!("{sys}/wireless")).exists()
                        || root.path(format!("{sys}/phy80211")).exists(),
                    signal: signals.iter().find(|(n, _)| *n == name).map(|(_, s)| *s),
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
        tree.file("/proc/net/dev", DEV)
            .file("/sys/class/net/wlan0/operstate", "up\n")
            .file("/sys/class/net/usb0/operstate", "down\n");
        let root = tree.root();
        let at = Instant::now();
        let first = Network::sample(&root, None, at).unwrap();
        assert_eq!(first.interfaces.len(), 2);
        let wlan = &first.interfaces[0];
        assert_eq!(
            (
                wlan.name.as_str(),
                wlan.received,
                wlan.sent,
                wlan.up,
                wlan.wireless
            ),
            ("wlan0", 1000, 2000, true, true)
        );
        assert!(!first.interfaces[1].up && !first.interfaces[1].wireless);
        assert!(first.wifi_up());
        assert_eq!(first.wifi_signal(), None, "without /proc/net/wireless");

        tree.file("/proc/net/dev", &DEV.replace("wlan0: 1000", "wlan0: 3000"));
        let next = Network::sample(&root, Some(&first), at + Duration::from_millis(500)).unwrap();
        assert_eq!(next.interfaces[0].receive_rate, Some(4000.0));
        assert_eq!(next.interfaces[0].send_rate, Some(0.0));
    }

    #[test]
    fn virtual_interfaces_count_only_where_there_is_no_other() {
        let tree = Tree::new();
        let line = |name: &str| format!("{name}: 1 0 0 0 0 0 0 0 1 0 0 0 0 0 0 0\n");
        let dev: String = ["lo", "veth0", "docker0", "eth0"].map(line).concat();
        tree.file("/proc/net/dev", &dev);
        let names = || -> Vec<String> {
            let network = Network::sample(&tree.root(), None, Instant::now()).unwrap();
            network.interfaces.into_iter().map(|i| i.name).collect()
        };
        assert_eq!(names(), ["veth0", "docker0", "eth0"]);
        tree.dir("/sys/class/net/eth0/device");
        assert_eq!(names(), ["eth0"]);
    }

    #[test]
    fn wireless_by_sysfs_whatever_the_name() {
        let tree = Tree::new();
        tree.file("/proc/net/dev", "x: 1 0 0 0 0 0 0 0 1 0 0 0 0 0 0 0\n")
            .file("/sys/class/net/x/operstate", "up")
            .dir("/sys/class/net/x/wireless");
        assert!(
            Network::sample(&tree.root(), None, Instant::now())
                .unwrap()
                .wifi_up()
        );
    }

    #[test]
    fn signal_from_the_level_or_the_link_quality() {
        let tree = Tree::new();
        tree.file("/proc/net/dev", DEV).file("/sys/class/net/wlan0/operstate", "up\n").file(
            "/proc/net/wireless",
            "Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE\n face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n wlan0: 0000   54.  -62.  -256        0      0      0      0     12        0\n",
        );
        let network = Network::sample(&tree.root(), None, Instant::now()).unwrap();
        assert_eq!(network.wifi_signal(), Some(76));
        assert_eq!(
            parse_wireless(" wlan1: 0000   35.  0.  0  0 0 0 0 0 0\n"),
            [("wlan1".to_owned(), 50)]
        );
    }
}
