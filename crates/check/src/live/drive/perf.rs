use subline_ipc::PerfCommand;

use crate::live::{
    Live,
    report::{Done, Step},
};

impl Live {
    pub(in crate::live) fn d_perf(&mut self) -> Step {
        let status = self.perf(PerfCommand::Status)?;
        self.save("perf-drive.json", &status);
        let ms = |us: u64| us as f64 / 1000.0;
        let detail = format!(
            "{} frames, gaps {:?}, build p99 {:.2} ms, render p99 {}, slow {} ({}), on a plane {} (format suits none {}, failed {})",
            status.frames,
            status.gaps,
            ms(status.build.p99_us),
            status
                .render
                .map_or("-".into(), |r| format!("{:.2} ms", ms(r.p99_us))),
            status.slow,
            status
                .culprits
                .iter()
                .map(|(n, c)| format!("{n} {c}"))
                .collect::<Vec<_>>()
                .join(", "),
            status.scanout[0],
            status.scanout[1],
            status.scanout[2]
        );
        // [잠정] more than one frame in twenty over its interval is felt.
        // A test compositor draws with pixman, often a debug build: its times say nothing of the device.
        if !self.drm()? {
            return Ok(Done::Info(format!("not the device's renderer: {detail}")));
        }
        if status.kept > 0 && status.slow * 20 > status.kept as u64 {
            return Err(format!("slow frames over 5%: {detail}"));
        }
        Ok(Done::Pass(detail))
    }
}
