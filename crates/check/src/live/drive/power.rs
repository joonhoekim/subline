use std::{fs, process::Command, time::Duration};

use subline_ipc::{PerfCommand, Request, Response};

use crate::live::{
    Live,
    report::{Done, Step},
};

impl Live {
    /// The device's own session, driving the displays through KMS: only it serves dmabuf.
    pub(super) fn drm(&self) -> Result<bool, String> {
        let Response::Version { protocols, .. } = self.send(&Request::Version)? else {
            return Err("no version".into());
        };
        Ok(protocols.iter().any(|p| p == "zwp_linux_dmabuf_v1")
            && !self
                .outputs()?
                .iter()
                .any(|o| o.name.starts_with("headless")))
    }

    pub(in crate::live) fn frames(&self) -> Result<u64, String> {
        Ok(self.perf(PerfCommand::Status)?.frames)
    }

    pub(in crate::live) fn d_screen_power(&mut self) -> Step {
        self.send(&Request::ScreenPower(false))?;
        self.until("the screen off", Duration::from_secs(2), |s| {
            s.state().ok().filter(|st| st.screen_off)
        })?;
        std::thread::sleep(Duration::from_millis(300));
        let a = self.frames()?;
        std::thread::sleep(Duration::from_secs(2));
        let off = self.frames()? - a;
        self.send(&Request::ScreenPower(true))?;
        self.until("the screen on", Duration::from_secs(2), |s| {
            s.state().ok().filter(|st| !st.screen_off)
        })?;
        // Off, it locks after lock.after_off; the steps after want it open.
        if self.state()?.locked {
            self.logind_unlock()?;
        }
        let b = self.frames()?;
        let on = self
            .until(
                "frames after the screen came on",
                Duration::from_secs(3),
                |s| s.frames().ok().filter(|f| *f > b),
            )
            .map(|f| f - b);
        self.settle();
        self.shot("screen-back");
        // A test compositor draws for its screenshots whether its screen is on or not.
        if off > 1 && self.drm()? {
            return Err(format!("{off} frames drawn in 2 s with the screen off"));
        }
        let on = on?;
        Ok(Done::Pass(format!(
            "off: {off} frames in 2 s; on: frames again ({on} at once)"
        )))
    }

    pub(in crate::live) fn d_vt(&mut self) -> Step {
        // Only the device's own session holds a VT; switching it under a test compositor would
        // take the screen from the owner's.
        if !self.drm()? {
            return Ok(Done::Skip("not a DRM session; no VT to switch".into()));
        }
        let Some(active) = fs::read_to_string("/sys/class/tty/tty0/active")
            .ok()
            .and_then(|s| {
                s.trim()
                    .strip_prefix("tty")
                    .and_then(|n| n.parse::<u32>().ok())
            })
        else {
            return Ok(Done::Skip("no VT (not on a console seat)".into()));
        };
        if Command::new("sudo")
            .args(["-n", "true"])
            .status()
            .map_or(true, |s| !s.success())
        {
            return Ok(Done::Skip("sudo asks for a password".into()));
        }
        let other = self.vt.unwrap_or(if active == 1 { 2 } else { 1 });
        let chvt = |n: u32| {
            Command::new("sudo")
                .args(["-n", "chvt", &n.to_string()])
                .status()
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    if s.success() {
                        Ok(())
                    } else {
                        Err(format!("chvt {n}: {s}"))
                    }
                })
        };
        chvt(other)?;
        std::thread::sleep(Duration::from_millis(800));
        let a = self.frames()?;
        std::thread::sleep(Duration::from_secs(2));
        let away = self.frames()? - a;
        let back = chvt(active);
        back?;
        let b = self.frames()?;
        let flowing = self.until("frames after coming back", Duration::from_secs(5), |s| {
            s.frames().ok().filter(|f| *f > b)
        });
        self.settle();
        self.shot("vt-back");
        let enabled = self.outputs()?.iter().filter(|o| o.enabled).count();
        if away > 1 {
            return Err(format!("{away} frames drawn while on tty{other}"));
        }
        flowing?;
        Ok(Done::Pass(format!(
            "tty{active} → tty{other} (0 frames there) → tty{active}: frames flow, {enabled} displays on"
        )))
    }
}
