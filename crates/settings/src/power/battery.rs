//! The battery as UPower and the kernel's power supply tell it, and words for it.

use std::collections::HashMap;

use subline_i18n::tr;

use crate::bus::{self, Props};

/// A power supply's `uevent` as `NAME=value`, without the `POWER_SUPPLY_` prefix.
pub fn uevent(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| {
            (
                k.strip_prefix("POWER_SUPPLY_").unwrap_or(k).to_owned(),
                v.trim().to_owned(),
            )
        })
        .collect()
}

fn number(sysfs: &HashMap<String, String>, key: &str) -> Option<f64> {
    sysfs.get(key)?.parse().ok()
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Battery {
    pub percent: f64,
    /// UPower's State: 1 charging, 2 discharging, 3 empty, 4 full, 5 waiting to charge,
    /// 6 waiting to discharge.
    pub state: u32,
    pub icon: String,
    /// Seconds until empty while discharging, or until full while charging.
    pub left: Option<i64>,
    /// Of the capacity it was built with, in percent.
    pub health: Option<f64>,
    pub cycles: Option<i64>,
    pub temperature: Option<f64>,
    pub rate: Option<f64>,
    /// Charging stops at the end and starts again below the start, in percent.
    pub limits: Option<(u32, u32)>,
    pub limit_on: Option<bool>,
}

pub fn battery(upower: &Props, sysfs: &HashMap<String, String>) -> Battery {
    let state: u32 = bus::get(upower, "State").unwrap_or(0);
    let positive = |key: &str| bus::get::<f64>(upower, key).filter(|v| *v > 0.0);
    let left = match state {
        1 => bus::get::<i64>(upower, "TimeToFull")
            .filter(|s| *s > 0)
            .or_else(|| number(sysfs, "TIME_TO_FULL_AVG").map(|s| s as i64)),
        2 => bus::get::<i64>(upower, "TimeToEmpty")
            .filter(|s| *s > 0)
            .or_else(|| number(sysfs, "TIME_TO_EMPTY_AVG").map(|s| s as i64)),
        _ => None,
    }
    .filter(|s| *s > 0 && *s < 7 * 24 * 3600);
    let health = match (positive("EnergyFull"), positive("EnergyFullDesign")) {
        (Some(full), Some(design)) => Some(full / design * 100.0),
        _ => number(sysfs, "STATE_OF_HEALTH").or_else(|| {
            match (
                number(sysfs, "CHARGE_FULL"),
                number(sysfs, "CHARGE_FULL_DESIGN"),
            ) {
                (Some(full), Some(design)) if design > 0.0 => Some(full / design * 100.0),
                _ => None,
            }
        }),
    }
    .filter(|h| *h > 0.0)
    .map(|h| h.min(100.0));
    let cycles = bus::get::<i32>(upower, "ChargeCycles")
        .map(i64::from)
        .filter(|c| *c >= 0)
        .or_else(|| number(sysfs, "CYCLE_COUNT").map(|c| c as i64));
    let temperature = positive("Temperature")
        .or_else(|| number(sysfs, "TEMP").map(|t| t / 10.0).filter(|t| *t > 0.0));
    let supported: bool = bus::get(upower, "ChargeThresholdSupported").unwrap_or(false);
    let limits = if supported {
        Some((
            bus::get(upower, "ChargeStartThreshold").unwrap_or(0),
            bus::get(upower, "ChargeEndThreshold").unwrap_or(100),
        ))
    } else {
        match (
            number(sysfs, "CHARGE_CONTROL_START_THRESHOLD"),
            number(sysfs, "CHARGE_CONTROL_END_THRESHOLD"),
        ) {
            (start, Some(end)) if end < 100.0 => Some((start.unwrap_or(0.0) as u32, end as u32)),
            _ => None,
        }
    };
    Battery {
        percent: bus::get(upower, "Percentage").unwrap_or(0.0),
        state,
        icon: bus::get(upower, "IconName").unwrap_or_default(),
        left,
        health,
        cycles,
        temperature,
        rate: positive("EnergyRate"),
        limits,
        limit_on: supported.then(|| bus::get(upower, "ChargeThresholdEnabled").unwrap_or(false)),
    }
}

pub fn state_text(state: u32) -> String {
    match state {
        1 => tr!("battery-charging"),
        2 | 6 => tr!("battery-discharging"),
        3 => tr!("battery-empty"),
        4 => tr!("battery-full"),
        5 => tr!("battery-pending"),
        _ => tr!("battery-unknown"),
    }
}

/// "1 h 5 min", "40 min", "under a minute".
pub fn duration_text(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => tr!("battery-under-a-minute"),
        (0, m) => tr!("battery-minutes", m = m),
        (h, 0) => tr!("battery-hours", h = h),
        (h, m) => tr!("battery-hours-minutes", h = h, m = m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{OwnedValue, Value};

    fn props(pairs: &[(&str, Value)]) -> Props {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    OwnedValue::try_from(v.try_clone().unwrap()).unwrap(),
                )
            })
            .collect()
    }

    const TABLET: &str = "POWER_SUPPLY_NAME=qcom-battmgr-bat\nPOWER_SUPPLY_STATUS=Charging\nPOWER_SUPPLY_HEALTH=Good\nPOWER_SUPPLY_CYCLE_COUNT=10\n\
        POWER_SUPPLY_CHARGE_CONTROL_START_THRESHOLD=70\nPOWER_SUPPLY_CHARGE_CONTROL_END_THRESHOLD=80\nPOWER_SUPPLY_CAPACITY=38\nPOWER_SUPPLY_TEMP=367\n\
        POWER_SUPPLY_TIME_TO_EMPTY_AVG=3932100\nPOWER_SUPPLY_TIME_TO_FULL_AVG=4760\nPOWER_SUPPLY_STATE_OF_HEALTH=100\n";

    #[test]
    fn upower_knows_little_and_sysfs_fills_in() {
        let upower = props(&[
            ("State", Value::U32(1)),
            ("Percentage", Value::F64(38.0)),
            ("EnergyFull", Value::F64(0.0)),
            ("EnergyFullDesign", Value::F64(0.0)),
            ("TimeToFull", Value::I64(0)),
            ("TimeToEmpty", Value::I64(0)),
            ("ChargeCycles", Value::I32(10)),
            ("Temperature", Value::F64(36.9)),
            ("ChargeThresholdSupported", Value::Bool(false)),
            ("ChargeThresholdEnabled", Value::Bool(true)),
        ]);
        let b = battery(&upower, &uevent(TABLET));
        assert_eq!(
            b.left,
            Some(4760),
            "charging: time to full, not the bogus time to empty"
        );
        assert_eq!(b.health, Some(100.0));
        assert_eq!(b.cycles, Some(10));
        assert_eq!(b.temperature, Some(36.9));
        assert_eq!(b.limits, Some((70, 80)));
        assert_eq!(b.limit_on, None, "UPower cannot change it here");
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(state_text(b.state), "충전 중")
        });
    }

    #[test]
    fn upower_first() {
        let upower = props(&[
            ("State", Value::U32(2)),
            ("EnergyFull", Value::F64(40.0)),
            ("EnergyFullDesign", Value::F64(50.0)),
            ("TimeToEmpty", Value::I64(7200)),
            ("ChargeCycles", Value::I32(-1)),
            ("ChargeThresholdSupported", Value::Bool(true)),
            ("ChargeThresholdEnabled", Value::Bool(false)),
            ("ChargeStartThreshold", Value::U32(75)),
            ("ChargeEndThreshold", Value::U32(80)),
        ]);
        let b = battery(&upower, &HashMap::new());
        assert_eq!(b.left, Some(7200));
        assert_eq!(b.health, Some(80.0));
        assert_eq!(b.cycles, None, "-1 is unknown");
        assert_eq!(b.temperature, None);
        assert_eq!((b.limits, b.limit_on), (Some((75, 80)), Some(false)));
    }

    #[test]
    fn charge_full_and_no_limit() {
        let sysfs = uevent(
            "POWER_SUPPLY_CHARGE_FULL=4000000\nPOWER_SUPPLY_CHARGE_FULL_DESIGN=5000000\nPOWER_SUPPLY_CHARGE_CONTROL_END_THRESHOLD=100\n",
        );
        let b = battery(&props(&[("State", Value::U32(4))]), &sysfs);
        assert_eq!(b.health, Some(80.0));
        assert_eq!(b.limits, None);
        assert_eq!(b.left, None);
    }

    #[test]
    fn durations() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(duration_text(4760), "1시간 19분");
            assert_eq!(duration_text(3600), "1시간");
            assert_eq!(duration_text(600), "10분");
            assert_eq!(duration_text(20), "1분 안");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(duration_text(4760), "1 h 19 min")
        });
    }
}
