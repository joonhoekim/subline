#![allow(dead_code)]

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use subline_ime::{Engine, Item, Kind, Link, Lost, Request, Start, State};

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_subline-ime");

/// Longer than anything takes: a test that gets there has failed.
pub const LONG: Duration = Duration::from_secs(60);

pub const RETURN: u32 = 0xff0d;
pub const ESCAPE: u32 = 0xff1b;
pub const BACKSPACE: u32 = 0xff08;
pub const LEFT: u32 = 0xff51;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_DOWN: u32 = 0xff56;

/// A home of the test's own, gone with it.
pub struct Home(PathBuf);

impl Home {
    pub fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("ime-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("run")).unwrap();
        Home(dir)
    }

    pub fn learned(&self) -> PathBuf {
        self.0.join("data/subline/ime")
    }

    pub fn run(&self) -> PathBuf {
        self.0.join("run")
    }

    /// Where the temporary profiles are.
    pub fn temporary(&self) -> PathBuf {
        // Safety: a system call without arguments.
        let own = format!("subline-ime-{}", unsafe { libc::geteuid() });
        self.run().join(own)
    }

    pub fn env(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        vec![
            ("HOME".into(), self.0.clone().into()),
            ("XDG_DATA_HOME".into(), self.0.join("data").into()),
            ("XDG_RUNTIME_DIR".into(), self.run().into()),
        ]
    }

    pub fn command(&self, args: &[&str]) -> std::process::Output {
        Command::new(PROGRAM)
            .args(args)
            .envs(self.env())
            .output()
            .unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Typist {
    pub link: Link,
    pub shown: State,
}

impl Typist {
    pub fn start(home: &Home, engines: &[Engine], fake: bool) -> Typist {
        let mut link = Link::start(&Start {
            program: PROGRAM.into(),
            engines: engines.to_vec(),
            fake,
            env: home.env(),
        })
        .unwrap();
        wait_ready(&mut link).unwrap();
        Typist {
            link,
            shown: State::default(),
        }
    }

    /// A helper with the engine open.
    pub fn open(home: &Home, engine: Engine, learn: bool) -> Typist {
        let mut typist = Typist::start(home, std::slice::from_ref(&engine), false);
        typist.ask(&Request::Open { engine, learn });
        assert_eq!(typist.link.trouble(), None);
        typist
    }

    pub fn ask(&mut self, request: &Request) -> &State {
        self.shown = self.link.ask(request, Instant::now() + LONG).unwrap();
        &self.shown
    }

    pub fn press(&mut self, sym: u32, shift: bool) -> &State {
        let us = char::from_u32(sym).filter(char::is_ascii_graphic);
        self.ask(&Request::Key {
            sym,
            shift,
            us: us.or((sym == 0x20).then_some(' ')),
        })
    }

    /// Types on a US keyboard; what was inserted on the way.
    pub fn keys(&mut self, keys: &str) -> String {
        keys.chars()
            .map(|c| {
                let shift = c.is_ascii_uppercase() || "~!@#$%^&*()_+{}|:\"<>?".contains(c);
                self.press(c as u32, shift).commit.clone()
            })
            .collect()
    }

    pub fn text(&self) -> String {
        self.shown.preedit.text()
    }

    pub fn kinds(&self) -> Vec<(&str, Kind)> {
        let segments = self.shown.preedit.segments.iter();
        segments.map(|s| (s.text.as_str(), s.kind)).collect()
    }

    pub fn items(&self) -> &[Item] {
        self.shown.candidates.as_ref().map_or(&[], |c| &c.items)
    }

    pub fn texts(&self) -> Vec<&str> {
        self.items().iter().map(|item| item.text.as_str()).collect()
    }

    pub fn id_of(&self, text: &str) -> i32 {
        let found = self.items().iter().find(|item| item.text == text);
        found
            .unwrap_or_else(|| panic!("no {text} in {:?}", self.texts()))
            .id
    }

    /// Lets the helper go and waits until it, and all it started, is gone.
    pub fn leave(self) {
        let processes = tree(self.link.pid().unwrap());
        drop(self.link);
        processes.iter().for_each(Process::wait_gone);
    }
}

pub fn wait_ready(link: &mut Link) -> Result<(), Lost> {
    while !link.ready()? {
        poll(link.fd().unwrap().as_raw_fd());
    }
    Ok(())
}

pub fn poll(fd: i32) {
    let mut fd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // Safety: one pollfd that lives through the call.
    let woken = unsafe { libc::poll(&mut fd, 1, LONG.as_millis() as i32) };
    assert!(woken > 0, "nothing happened in {LONG:?}");
}

/// A process that is known by a descriptor, so that its number cannot come to mean another.
pub struct Process {
    pub pid: u32,
    fd: OwnedFd,
}

impl Process {
    pub fn open(pid: u32) -> Process {
        // Safety: the call gives a new descriptor or -1.
        let fd = unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
            assert!(fd >= 0, "no process {pid}");
            OwnedFd::from_raw_fd(fd)
        };
        Process { pid, fd }
    }

    pub fn wait_gone(&self) {
        poll(self.fd.as_raw_fd());
    }

    pub fn kill(&self) {
        // Safety: a signal to a process this test started.
        unsafe { libc::kill(self.pid as i32, libc::SIGKILL) };
    }

    pub fn name(&self) -> String {
        let name = std::fs::read_to_string(format!("/proc/{}/comm", self.pid));
        name.unwrap_or_default().trim().to_string()
    }

    /// What it keeps in memory, and what of that no file backs, in kB.
    pub fn memory(&self) -> (u64, u64) {
        let text = std::fs::read_to_string(format!("/proc/{}/smaps_rollup", self.pid)).unwrap();
        let of = |name: &str| {
            let line = text.lines().find(|l| l.starts_with(name)).unwrap();
            line.split_whitespace().nth(1).unwrap().parse().unwrap()
        };
        (of("Rss:"), of("Anonymous:"))
    }
}

/// The process and all below it.
pub fn tree(pid: u32) -> Vec<Process> {
    let mut found = vec![Process::open(pid)];
    let mut at = 0;
    while at < found.len() {
        let tasks = std::fs::read_dir(format!("/proc/{}/task", found[at].pid)).unwrap();
        for task in tasks.flatten() {
            let children = std::fs::read_to_string(task.path().join("children"));
            for child in children.unwrap_or_default().split_whitespace() {
                found.push(Process::open(child.parse().unwrap()));
            }
        }
        at += 1;
    }
    found
}

/// Runs the helper below a shell, kills the shell with a signal it cannot see coming, and expects
/// the end of everything below, with the pipes of the helper still open.
pub fn dies_with_its_parent(home: &Home, args: &str, below: &[&str]) {
    use std::io::{BufRead, BufReader};
    let mut shell = Command::new("/bin/sh")
        .args(["-c", &format!("exec 3<&0; '{PROGRAM}' {args} <&3 & wait")])
        .envs(home.env())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    let mut out = BufReader::new(shell.stdout.take().unwrap());
    out.read_line(&mut ready).unwrap();
    assert_eq!(ready, "{\"ready\":true}\n");
    let processes = tree(shell.id());
    let names: Vec<String> = processes[1..].iter().map(Process::name).collect();
    assert_eq!(names, below);
    shell.kill().unwrap();
    processes[1..].iter().for_each(Process::wait_gone);
    shell.wait().unwrap();
}

pub fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}
