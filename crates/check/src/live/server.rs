use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use crate::inject::{Command as Inject, Ready};

/// `subline-check inject serve`, as root when /dev/uinput is root's.
pub(super) struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    pub(super) ready: Ready,
}

impl Server {
    pub(super) fn start(isolated: bool) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let writable = fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .is_ok();
        let mut command = if writable {
            Command::new(&exe)
        } else {
            let mut sudo = Command::new("sudo");
            sudo.arg("-n").arg(&exe);
            sudo
        };
        command.arg("inject");
        if isolated {
            command.arg("--isolated");
        }
        command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().map_err(|e| format!("injector: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).map_err(|e| e.to_string())?;
        let ready: Ready = serde_json::from_str(&line).map_err(|_| format!("injector did not start (no /dev/uinput access? run tools/check/install.sh): {line:?}"))?;
        Ok(Self {
            child,
            stdin,
            stdout,
            ready,
        })
    }

    pub(super) fn send(&mut self, command: &Inject) -> Result<(), String> {
        writeln!(self.stdin, "{}", serde_json::to_string(command).unwrap())
            .map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        match line.trim() {
            "ok" => Ok(()),
            other => Err(other.to_owned()),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Closing stdin ends it; it removes its devices on the way out.
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
