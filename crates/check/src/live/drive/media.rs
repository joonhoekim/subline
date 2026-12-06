use std::{
    process::{Command, Stdio},
    time::Duration,
};

use subline_ipc::Event;

use crate::live::{
    Live, have,
    report::{Done, Step},
};

impl Live {
    pub(in crate::live) fn d_mpv(&mut self) -> Step {
        if !have("mpv") {
            return Ok(Done::Skip("mpv not installed".into()));
        }
        let mark = self.mark();
        // Never let mpv fall back to driving the panel itself (vo=gpu's drm context), and without
        // dmabuf (a test compositor) draw into shared memory.
        let vo: &[&str] = if self.drm()? {
            &["--vo=gpu", "--gpu-context=wayland"]
        } else {
            &["--vo=wlshm"]
        };
        let child = Command::new("mpv")
            .args(vo)
            .args([
                "--fs",
                "--no-audio",
                "--ao=null",
                "--loop=inf",
                "--osc=no",
                "--title=subline-check",
                "--force-window=yes",
                "av://lavfi:testsrc=size=640x360:rate=30",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        self.children.push(child);
        let Some(Event::WindowOpened { window, .. }) = self.event_since(mark, Duration::from_secs(20), |e| matches!(e, Event::WindowOpened { window, .. } if window.app_id.as_deref() == Some("mpv"))) else {
            return Err("no mpv window in 20 s".into());
        };
        self.opened.push(window.id);
        let id = window.id;
        self.until(
            "mpv --fs to cover the display",
            Duration::from_secs(5),
            |s| s.tile_of(id).filter(|c| c.fullscreen),
        )?;
        self.settle();
        self.shot("mpv-fullscreen");
        self.keys(&["F11"])?;
        self.until(
            "F11 to bring it back to its tile",
            Duration::from_secs(3),
            |s| s.tile_of(id).filter(|c| !c.fullscreen),
        )?;
        self.settle();
        self.shot("mpv-tiled");
        self.keys(&["F11"])?;
        self.until(
            "F11 to cover the display again",
            Duration::from_secs(3),
            |s| s.tile_of(id).filter(|c| c.fullscreen),
        )?;
        self.keys(&["F11"])?;
        self.until("F11 once more to its tile", Duration::from_secs(3), |s| {
            s.tile_of(id).filter(|c| !c.fullscreen)
        })?;
        self.settle();
        Ok(Done::Pass(format!(
            "mpv {id}: --fs covered the display, F11 toggled it off, on and off"
        )))
    }

    pub(in crate::live) fn d_media(&mut self) -> Step {
        if !self.opened.iter().any(|id| {
            self.tile_of(*id)
                .is_some_and(|c| c.window.app_id.as_deref() == Some("mpv"))
        }) {
            return Ok(Done::Skip("no mpv window".into()));
        }
        let player = self.until("mpv's MPRIS player", Duration::from_secs(10), |s| {
            s.state().ok()?.media_player.filter(|p| p.contains("mpv"))
        })?;
        Ok(Done::Pass(format!("the media tab follows {player}")))
    }
}
