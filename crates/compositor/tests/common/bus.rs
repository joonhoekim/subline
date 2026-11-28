use std::{
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
};

/// A session bus of the test's own, so the desktop's services are left alone. What it starts
/// (the portal, gnome-keyring, gvfs) gets a runtime dir and home of its own too: in the owner's,
/// gnome-keyring hangs on the session's keyring and the portal waits 25 s for it.
pub struct Bus {
    daemon: Child,
    dir: PathBuf,
    pub address: String,
}

impl Bus {
    pub fn start() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "subline-bus-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .env("XDG_RUNTIME_DIR", &dir)
            .env("HOME", &dir)
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        Self {
            daemon,
            dir,
            address: address.trim().to_owned(),
        }
    }

    /// A call on the notification server, its answer as gdbus prints it.
    pub fn gdbus(&self, method: &str, args: &[&str]) -> Option<String> {
        let out = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
            ])
            .arg("--method")
            .arg(format!("org.freedesktop.Notifications.{method}"))
            .args(args)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// A notification of Files'; its id.
    pub fn notify(&self, replaces: u32, summary: &str, body: &str, actions: &str) -> u32 {
        self.notify_as("Files", replaces, summary, body, actions)
    }

    pub fn notify_as(
        &self,
        app: &str,
        replaces: u32,
        summary: &str,
        body: &str,
        actions: &str,
    ) -> u32 {
        self.notify_hinted(app, replaces, summary, body, actions, "{}")
    }

    /// With `hints` as gdbus writes a dictionary: `{'value': <int32 40>}`.
    pub fn notify_hinted(
        &self,
        app: &str,
        replaces: u32,
        summary: &str,
        body: &str,
        actions: &str,
        hints: &str,
    ) -> u32 {
        let args = [
            app,
            &replaces.to_string(),
            "''",
            summary,
            body,
            actions,
            hints,
            "--",
            "-1",
        ];
        let out = super::wait_for("the notification server", || self.gdbus("Notify", &args));
        out.trim_start_matches("(uint32 ")
            .trim_end_matches(",)")
            .parse()
            .unwrap()
    }

    /// gdbus watching the notification server's signals.
    pub fn monitor(&self) -> Child {
        Command::new("gdbus")
            .args([
                "monitor",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
            ])
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
