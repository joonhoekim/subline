//! Temperatures from hwmon (temp*_input with their labels) and thermal zones.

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

fn hwmon(root: &Root) -> Vec<Temperature> {
    let mut out = Vec::new();
    for chip in root.entries("/sys/class/hwmon") {
        let dir = format!("/sys/class/hwmon/{chip}");
        let source = root.value(format!("{dir}/name")).unwrap_or_else(|| chip.clone());
        for input in root.entries(&dir).into_iter().filter(|f| f.starts_with("temp") && f.ends_with("_input")) {
            let Some(milli) = root.number::<i64>(format!("{dir}/{input}")) else { continue };
            let name = input.trim_end_matches("_input");
            let label = root.value(format!("{dir}/{name}_label")).filter(|l| !l.is_empty()).unwrap_or_else(|| name.to_owned());
            out.push(Temperature { source: source.clone(), label, celsius: milli as f64 / 1000.0 });
        }
    }
    out
}

fn zones(root: &Root) -> Vec<Temperature> {
    root.entries("/sys/class/thermal")
        .into_iter()
        .filter(|z| z.starts_with("thermal_zone"))
        .filter_map(|zone| {
            let dir = format!("/sys/class/thermal/{zone}");
            let milli = root.number::<i64>(format!("{dir}/temp"))?;
            Some(Temperature { source: root.value(format!("{dir}/type")).unwrap_or_else(|| zone.clone()), label: zone, celsius: milli as f64 / 1000.0 })
        })
        .collect()
}

impl Sampler for Sensors {
    fn probe(root: &Root) -> Availability {
        Self::sample(root, None, Instant::now()).is_some().into()
    }

    fn sample(root: &Root, _prev: Option<&Self>, _at: Instant) -> Option<Self> {
        let mut temperatures = hwmon(root);
        temperatures.extend(zones(root));
        (!temperatures.is_empty()).then_some(Sensors { temperatures })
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
            .file("/sys/class/thermal/thermal_zone0/type", "cpu_0_1_0_thermal\n")
            .file("/sys/class/thermal/thermal_zone0/temp", "-1500\n")
            .file("/sys/class/thermal/cooling_device0/type", "fan\n");
        let s = Sensors::sample(&tree.root(), None, Instant::now()).unwrap();
        let got: Vec<(&str, &str, f64)> = s.temperatures.iter().map(|t| (t.source.as_str(), t.label.as_str(), t.celsius)).collect();
        assert_eq!(got, [("k10temp", "Tctl", 45.5), ("k10temp", "temp3", 40.0), ("cpu_0_1_0_thermal", "thermal_zone0", -1.5)]);
    }

    #[test]
    fn none() {
        assert_eq!(Sensors::probe(&Tree::new().root()), Availability::Unavailable);
    }
}
