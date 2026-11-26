use std::{collections::BTreeMap, fs, time::Instant};

use serde::Serialize;

use crate::live::Live;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skip,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub phase: String,
    pub name: String,
    pub status: Status,
    pub detail: String,
    pub shots: Vec<String>,
    pub seconds: f64,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub started: String,
    pub socket: String,
    pub wayland: String,
    pub compositor_pid: Option<u32>,
    pub via: String,
    pub intrusive: String,
    pub checks: Vec<Check>,
    pub facts: BTreeMap<String, serde_json::Value>,
}

pub(super) enum Done {
    Pass(String),
    Skip(String),
    Info(String),
}
pub(super) type Step = Result<Done, String>;

impl Live {
    pub(super) fn record(
        &mut self,
        phase: &str,
        name: &str,
        started: Instant,
        result: Step,
    ) -> bool {
        let (status, detail) = match result {
            Ok(Done::Pass(d)) => (Status::Pass, d),
            Ok(Done::Skip(d)) => (Status::Skip, d),
            Ok(Done::Info(d)) => (Status::Info, d),
            Err(d) => (Status::Fail, d),
        };
        let mark = match status {
            Status::Pass => "pass",
            Status::Fail => "FAIL",
            Status::Skip => "skip",
            Status::Info => "info",
        };
        println!("{mark:>4}  {phase}/{name}: {detail}");
        self.report.checks.push(Check {
            phase: phase.into(),
            name: name.into(),
            status,
            detail,
            shots: std::mem::take(&mut self.shots),
            seconds: started.elapsed().as_secs_f64(),
        });
        self.write();
        status != Status::Fail
    }

    pub(super) fn fact(&mut self, key: &str, value: impl Serialize) {
        if let Ok(v) = serde_json::to_value(value) {
            self.report.facts.insert(key.into(), v);
        }
    }

    pub(super) fn save(&self, name: &str, value: &impl Serialize) {
        if let Ok(s) = serde_json::to_string_pretty(value) {
            let _ = fs::write(self.out.join(name), s);
        }
    }

    pub(super) fn write(&self) {
        self.save("report.json", &self.report);
        let mut md = format!(
            "# subline live check {}\n\n- socket: `{}` (pid {:?}), WAYLAND_DISPLAY={}\n- input: {}\n- driving phase: {}\n\n| phase | check | status | detail | screenshots |\n| --- | --- | --- | --- | --- |\n",
            self.report.started,
            self.report.socket,
            self.report.compositor_pid,
            self.report.wayland,
            self.report.via,
            self.report.intrusive
        );
        for c in &self.report.checks {
            let shots: Vec<String> = c.shots.iter().map(|s| format!("[{s}]({s})")).collect();
            md.push_str(&format!(
                "| {} | {} | {:?} | {} | {} |\n",
                c.phase,
                c.name,
                c.status,
                c.detail.replace('|', "\\|").replace('\n', "<br>"),
                shots.join(" ")
            ));
        }
        let failed: Vec<&Check> = self
            .report
            .checks
            .iter()
            .filter(|c| c.status == Status::Fail)
            .collect();
        md.push_str(&format!(
            "\n{} checks, {} failed.\n",
            self.report.checks.len(),
            failed.len()
        ));
        let _ = fs::write(self.out.join("report.md"), md);
    }
}
