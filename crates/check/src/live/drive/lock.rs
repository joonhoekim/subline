use std::{
    io::Read,
    process::{Command, Stdio},
    time::Duration,
};

use subline_ipc::{Action, Request, Socket};

use crate::live::{
    Live,
    report::{Done, Step},
};

impl Live {
    /// Drives at once; a locked session is unlocked through logind first.
    pub(in crate::live) fn gate(&mut self) -> Result<String, String> {
        if !self.hooks {
            return Err("this subline has no check hooks (idle time, sensor, inputs); install a newer build".into());
        }
        let state = self.state()?;
        if !state.locked {
            return Ok("unlocked".into());
        }
        let session = self.logind_unlock()?;
        self.relock = Some(session.clone());
        Ok(format!(
            "was locked: unlocked session {session} through logind, locked again at the end"
        ))
    }

    /// The lock let go through logind, as `loginctl unlock-session`; the session's id.
    pub(super) fn logind_unlock(&self) -> Result<String, String> {
        let session = self.state()?.power.session.ok_or(
            "the session is locked and this subline hears no logind session to unlock it through",
        )?;
        loginctl("unlock-session", &session)?;
        self.until("logind's unlock", Duration::from_secs(5), |s| {
            s.state().ok().filter(|st| !st.locked)
        })
        .map_err(|e| format!("{e}: a lock client (lock.command) is not let go by logind"))?;
        Ok(session)
    }

    /// Locked again if it was found locked.
    pub(in crate::live) fn d_relock(&mut self) -> Step {
        let Some(session) = self.relock.take() else {
            return Ok(Done::Skip("it was not locked".into()));
        };
        loginctl("lock-session", &session)?;
        self.until("the session locked again", Duration::from_secs(5), |s| {
            s.state().ok().filter(|st| st.locked)
        })?;
        Ok(Done::Pass(format!(
            "session {session} locked again, as it was found"
        )))
    }

    /// The own lock (locked by the action, let go by logind), then a lock client.
    pub(in crate::live) fn d_lock(&mut self) -> Step {
        let own = self.lock_own()?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut child = Command::new(exe)
            .args(["lock", "--seconds", "4"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let locked = self.until("the session to lock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.locked)
        });
        let refused = matches!(
            Socket::connect_to(&self.socket)
                .and_then(|mut s| s.send(&Request::action(Action::Overview))),
            Ok(Err(_))
        );
        std::thread::sleep(Duration::from_millis(500));
        self.shot("locked");
        let status = child.wait().map_err(|e| e.to_string())?;
        let mut said = String::new();
        if let Some(mut out) = child.stderr.take() {
            let _ = out.read_to_string(&mut said);
        }
        let unlocked = self.until("the session to unlock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.locked)
        });
        self.settle();
        self.shot("unlocked");
        locked?;
        unlocked?;
        if !status.success() {
            return Err(format!("the lock client: {status} {}", said.trim()));
        }
        if !refused {
            return Err("an IPC shell action went through while locked".into());
        }
        Ok(Done::Pass(format!(
            "{own}; ext-session-lock: locked, IPC actions refused, unlocked after 4 s"
        )))
    }

    /// The `lock` action locks with the own lock screen; logind's unlock lets it go.
    fn lock_own(&mut self) -> Result<String, String> {
        let state = self.state()?;
        let Some(session) = state.power.session.clone() else {
            return Ok("own lock not driven: no logind session would let it go".into());
        };
        let config = subline_config::file::read_or_empty(&subline_config::file::config_path())
            .unwrap_or_default();
        if !subline_config::Settings::parse(&config)
            .0
            .text("lock.command")
            .is_empty()
        {
            return Ok(
                "own lock not driven: lock.command is set, and logind does not let its client go"
                    .into(),
            );
        }
        self.send(&Request::action(Action::Lock))?;
        let locked = self.until("the own lock shown", Duration::from_secs(5), |s| {
            s.state()
                .ok()
                .filter(|st| st.locked && st.power.lock == "locked")
        });
        let holder = locked.as_ref().ok().and_then(|st| st.power.holder.clone());
        std::thread::sleep(Duration::from_millis(300));
        self.shot("own-lock");
        self.logind_unlock()?;
        self.settle();
        locked?;
        match holder.as_deref() {
            Some("own") => Ok(format!(
                "own lock: locked, shown, let go by logind (session {session})"
            )),
            other => Err(format!(
                "the lock action was held by {other:?}, not the own lock (lock.command set?)"
            )),
        }
    }
}

/// `loginctl <verb> <session>`, through sudo when logind asks for more than the user.
fn loginctl(verb: &str, session: &str) -> Result<(), String> {
    let ok = |c: &mut Command| {
        c.stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if ok(Command::new("loginctl").args([verb, session]))
        || ok(Command::new("sudo").args(["-n", "loginctl", verb, session]))
    {
        Ok(())
    } else {
        Err(format!("loginctl {verb} {session} failed"))
    }
}
