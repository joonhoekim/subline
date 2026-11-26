//! Temperatures from hwmon (temp*_input with their labels) and the thermal zones hwmon does not
//! already show. Where they are is found once ([`Sensors::inputs`]) and read at each sample.

use std::time::Instant;

use crate::{Availability, Root, Sampler};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sensors {
    pub temperatures: Vec<Temperature>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Temperature {
    /// The hwmon chip's name or the thermal zone's type.
    pub source: String,
    /// temp*_label where the chip has one, else the input's name ("temp1").
    pub label: String,
    pub celsius: f64,
}

/// A temperature file and what it is called: found once, read at every sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    path: String,
    source: String,
    label: String,
}

/// Chip and zone names of a processor's temperatures.
const CPU: [&str; 5] = ["cpu", "coretemp", "k10temp", "zenpower", "x86_pkg_temp"];

/// Whether a temperature's chip or zone is the processor's.
pub fn is_cpu(source: &str) -> bool {
    let source = source.to_lowercase();
    CPU.iter().any(|n| source.starts_with(n))
}

impl Input {
    pub fn is_cpu(&self) -> bool {
        is_cpu(&self.source)
    }
}

fn hwmon(root: &Root) -> Vec<Input> {
    let mut out = Vec::new();
    for chip in root.entries("/sys/class/hwmon") {
        let dir = format!("/sys/class/hwmon/{chip}");
        let source = root
            .value(format!("{dir}/name"))
            .unwrap_or_else(|| chip.clone());
        for input in root
            .entries(&dir)
            .into_iter()
            .filter(|f| f.starts_with("temp") && f.ends_with("_input"))
        {
            let name = input.trim_end_matches("_input");
            let label = root
                .value(format!("{dir}/{name}_label"))
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| name.to_owned());
            out.push(Input {
                path: format!("{dir}/{input}"),
                source: source.clone(),
                label,
            });
        }
    }
    out
}

/// The zones hwmon does not show already: reading one can ask the firmware.
fn zones(root: &Root) -> Vec<Input> {
    root.entries("/sys/class/thermal")
        .into_iter()
        .filter(|z| z.starts_with("thermal_zone"))
        .filter_map(|zone| {
            let dir = format!("/sys/class/thermal/{zone}");
            if root.entries(&dir).iter().any(|e| e.starts_with("hwmon")) {
                return None;
            }
            Some(Input {
                path: format!("{dir}/temp"),
                source: root
                    .value(format!("{dir}/type"))
                    .unwrap_or_else(|| zone.clone()),
                label: zone,
            })
        })
        .collect()
}

impl Sensors {
    /// Every temperature file there is.
    pub fn inputs(root: &Root) -> Vec<Input> {
        let mut inputs = hwmon(root);
        inputs.extend(zones(root));
        inputs
    }

    /// `inputs` read now; one that cannot be read is left out.
    pub fn read(root: &Root, inputs: &[Input]) -> Option<Self> {
        let temperatures: Vec<Temperature> = inputs
            .iter()
            .filter_map(|i| {
                Some(Temperature {
                    source: i.source.clone(),
                    label: i.label.clone(),
                    celsius: root.number::<i64>(&i.path)? as f64 / 1000.0,
                })
            })
            .collect();
        (!temperatures.is_empty()).then_some(Sensors { temperatures })
    }
}

impl Sampler for Sensors {
    fn probe(root: &Root) -> Availability {
        Self::sample(root, None, Instant::now()).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        Self::read(root, &Self::inputs(root))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    #[test]
    fn hwmon_and_zones() {
        let tree = Tree::new();
        tree.file("/sys/class/hwmon/hwmon0/name", "k10temp\n")
            .file("/sys/class/hwmon/hwmon0/temp1_input", "45500\n")
            .file("/sys/class/hwmon/hwmon0/temp1_label", "Tctl\n")
            .file("/sys/class/hwmon/hwmon0/temp3_input", "40000\n")
            .file("/sys/class/hwmon/hwmon0/fan1_input", "1200\n")
            .file("/sys/class/hwmon/hwmon1/name", "nvme\n")
            .file(
                "/sys/class/thermal/thermal_zone0/type",
                "cpu_0_1_0_thermal\n",
            )
            .file("/sys/class/thermal/thermal_zone0/temp", "-1500\n")
            .file("/sys/class/hwmon/hwmon2/name", "skin_thermal\n")
            .file("/sys/class/hwmon/hwmon2/temp1_input", "31000\n")
            .file("/sys/class/thermal/thermal_zone1/type", "skin-thermal\n")
            .file("/sys/class/thermal/thermal_zone1/temp", "31000\n")
            .file(
                "/sys/class/thermal/thermal_zone1/hwmon2/name",
                "skin_thermal\n",
            )
            .file("/sys/class/thermal/cooling_device0/type", "fan\n");
        let s = Sensors::sample(&tree.root(), None, Instant::now()).unwrap();
        let got: Vec<(&str, &str, f64)> = s
            .temperatures
            .iter()
            .map(|t| (t.source.as_str(), t.label.as_str(), t.celsius))
            .collect();
        assert_eq!(
            got,
            [
                ("k10temp", "Tctl", 45.5),
                ("k10temp", "temp3", 40.0),
                ("skin_thermal", "temp1", 31.0),
                ("cpu_0_1_0_thermal", "thermal_zone0", -1.5)
            ],
            "a zone hwmon shows is read once"
        );
    }

    #[test]
    fn the_processors_by_name() {
        assert!(is_cpu("cpu_0_1_0_thermal") && is_cpu("coretemp") && is_cpu("k10temp"));
        assert!(!is_cpu("batt_thermal") && !is_cpu("gpuss_0_thermal") && !is_cpu("acpitz"));
    }

    #[test]
    fn inputs_found_once_read_anew() {
        let tree = Tree::new();
        tree.file("/sys/class/hwmon/hwmon0/name", "cpu\n")
            .file("/sys/class/hwmon/hwmon0/temp1_input", "40000\n");
        let inputs = Sensors::inputs(&tree.root());
        tree.file("/sys/class/hwmon/hwmon0/temp1_input", "41000\n");
        assert_eq!(
            Sensors::read(&tree.root(), &inputs).unwrap().temperatures[0].celsius,
            41.0
        );
        std::fs::remove_file(tree.root().path("/sys/class/hwmon/hwmon0/temp1_input")).unwrap();
        assert_eq!(
            Sensors::read(&tree.root(), &inputs),
            None,
            "a file gone is left out"
        );
    }

    #[test]
    fn none() {
        assert_eq!(
            Sensors::probe(&Tree::new().root()),
            Availability::Unavailable
        );
    }
}
