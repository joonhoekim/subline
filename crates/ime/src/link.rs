use crate::protocol::{Engine, LINE_LIMIT, Ready, Reply, Request, State};
use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A helper that is not ready by then will not be.
pub const START_LIMIT: Duration = Duration::from_secs(10);

/// What a helper that was let go of may take to write down what it learned.
const LEAVE_LIMIT: Duration = Duration::from_secs(3);

/// All of the environment a helper is given.
const ENVIRONMENT: [&str; 6] = [
    "HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "TMPDIR",
    "SUBLINE_IME_DATA",
    "LD_LIBRARY_PATH",
];

/// `subline-ime` as it is installed: beside the running program.
pub fn program() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("subline-ime")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| "subline-ime".into())
}

#[derive(Debug, Clone, Default)]
pub struct Start {
    pub program: PathBuf,
    /// Warmed up before the helper is ready. Any other starts at its `Open`, which then may well
    /// take longer than a key is given.
    pub engines: Vec<Engine>,
    /// The engine of the tests in the place of them all.
    pub fake: bool,
    /// Over the few variables handed on.
    pub env: Vec<(OsString, OsString)>,
}

/// Why there is no helper any more. Whatever it was asked last may have been done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// It ended, or closed its pipe.
    Gone,
    /// It did not answer in time.
    Late,
    /// It said something that is no reply.
    Broken,
}

impl std::fmt::Display for Lost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Lost::Gone => "it ended",
            Lost::Late => "it did not answer in time",
            Lost::Broken => "its answer made no sense",
        })
    }
}

impl std::error::Error for Lost {}

/// One run of the helper. After a loss it is of no more use: the pipes are closed and the process
/// is killed. Dropped while it lives, the helper saves what it learned and ends by itself.
#[derive(Debug)]
pub struct Link {
    wire: Option<Wire>,
    child: Option<Child>,
    started: Instant,
    ready: bool,
    trouble: Option<String>,
}

impl Link {
    /// Starts the helper and does not wait for it. Call it on a thread that stays, such as the
    /// main one: the kernel ends the helper together with the thread that started it.
    pub fn start(start: &Start) -> std::io::Result<Link> {
        let mut command = Command::new(&start.program);
        if start.fake {
            command.arg("--fake");
        }
        command
            .args(start.engines.iter().map(Engine::to_string))
            .env_clear()
            .envs(
                ENVIRONMENT
                    .iter()
                    .filter_map(|name| Some((name, std::env::var_os(name)?))),
            )
            .envs(start.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // An engine that crashes may quote there what it was converting.
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let ends = child.stdin.take().zip(child.stdout.take());
        let mut link = Link {
            wire: None,
            child: Some(child),
            started: Instant::now(),
            ready: false,
            trouble: None,
        };
        let wire = ends
            .ok_or_else(|| ErrorKind::BrokenPipe.into())
            .and_then(|(to, from)| Wire::new(to.into(), from.into()));
        match wire {
            Ok(wire) => link.wire = Some(wire),
            Err(error) => {
                link.lose();
                return Err(error);
            }
        }
        Ok(link)
    }

    /// Becomes readable when the helper is ready and when it is gone: then call `ready`. None
    /// after a loss.
    pub fn fd(&self) -> Option<BorrowedFd<'_>> {
        self.wire.as_ref().map(|wire| wire.from.as_fd())
    }

    /// Whether requests may be asked. Never waits. For a helper that never says a word it has to
    /// be called once more after `START_LIMIT`.
    pub fn ready(&mut self) -> Result<bool, Lost> {
        let found = self.look();
        if found.is_err() {
            self.lose();
        }
        found
    }

    fn look(&mut self) -> Result<bool, Lost> {
        let wire = self.wire.as_mut().ok_or(Lost::Gone)?;
        wire.take_in()?;
        if self.ready {
            return if wire.got.is_empty() {
                Ok(true)
            } else {
                Err(Lost::Broken)
            };
        }
        if let Some(line) = wire.whole_line()? {
            let ready: Ready = serde_json::from_slice(&line).map_err(|_| Lost::Broken)?;
            self.ready = ready.ready;
        }
        if !self.ready && self.started.elapsed() > START_LIMIT {
            return Err(Lost::Late);
        }
        Ok(self.ready)
    }

    /// Asks and waits for the answer, on the pipes alone and never past `deadline`. Only after
    /// `ready` said true. A request the helper refused gives the empty state it is in then, and
    /// `trouble` says why.
    pub fn ask(&mut self, request: &Request, deadline: Instant) -> Result<State, Lost> {
        self.trouble = None;
        match self.exchange(request, deadline) {
            Ok(Reply::State(state)) => Ok(state),
            Ok(Reply::Error { what }) => {
                self.trouble = Some(what);
                Ok(State::default())
            }
            Err(lost) => {
                self.lose();
                Err(lost)
            }
        }
    }

    /// Why the last request was refused.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    fn exchange(&mut self, request: &Request, deadline: Instant) -> Result<Reply, Lost> {
        if !self.look()? {
            return Err(Lost::Late);
        }
        let wire = self.wire.as_mut().ok_or(Lost::Gone)?;
        let mut line = serde_json::to_vec(request).map_err(|_| Lost::Broken)?;
        line.push(b'\n');
        wire.send(&line, deadline, &Instant::now)?;
        let line = wire.receive(deadline, &Instant::now)?;
        serde_json::from_slice(&line).map_err(|_| Lost::Broken)
    }

    fn lose(&mut self) {
        self.wire = None;
        self.ready = false;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            reap(child, Duration::ZERO);
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.wire = None;
        if let Some(child) = self.child.take() {
            reap(child, LEAVE_LIMIT);
        }
    }
}

/// Waits for the end of `child` on a thread of its own, and kills it after `patience`. Without a
/// thread to be had, it stays a zombie until this process ends.
fn reap(mut child: Child, patience: Duration) {
    let until = Instant::now() + patience;
    let _ = std::thread::Builder::new()
        .name("ime-reaper".into())
        .spawn(move || {
            while Instant::now() < until {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
}

type Clock<'a> = &'a dyn Fn() -> Instant;

/// Both pipes of a helper, neither of which blocks.
#[derive(Debug)]
struct Wire {
    to: File,
    from: File,
    got: Vec<u8>,
}

impl Wire {
    fn new(to: OwnedFd, from: OwnedFd) -> std::io::Result<Wire> {
        for fd in [&to, &from] {
            // Safety: fcntl on a descriptor this function owns.
            let done = unsafe {
                let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK)
            };
            if done < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(Wire {
            to: to.into(),
            from: from.into(),
            got: Vec::new(),
        })
    }

    fn send(&mut self, line: &[u8], deadline: Instant, now: Clock) -> Result<(), Lost> {
        let mut left = line;
        while !left.is_empty() {
            match self.to.write(left) {
                Ok(0) => return Err(Lost::Gone),
                Ok(n) => left = &left[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    wait(&self.to, libc::POLLOUT, deadline, now)?
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(Lost::Gone),
            }
        }
        Ok(())
    }

    fn receive(&mut self, deadline: Instant, now: Clock) -> Result<Vec<u8>, Lost> {
        loop {
            self.take_in()?;
            let line = self.whole_line()?;
            if now() >= deadline {
                return Err(Lost::Late);
            }
            match line {
                Some(line) => return Ok(line),
                None => wait(&self.from, libc::POLLIN, deadline, now)?,
            }
        }
    }

    /// Reads what is there, up to the end of a line.
    fn take_in(&mut self) -> Result<(), Lost> {
        let mut chunk = [0; 16 << 10];
        while !self.got.contains(&b'\n') {
            match self.from.read(&mut chunk) {
                Ok(0) => return Err(Lost::Gone),
                Ok(n) => self.got.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(Lost::Gone),
            }
            if self.got.len() > LINE_LIMIT {
                return Err(Lost::Broken);
            }
        }
        Ok(())
    }

    /// The line that is there, which has to be all there is: nothing is said unasked.
    fn whole_line(&mut self) -> Result<Option<Vec<u8>>, Lost> {
        match self.got.iter().position(|b| *b == b'\n') {
            None => Ok(None),
            Some(end) if end + 1 == self.got.len() => Ok(Some(std::mem::take(&mut self.got))),
            Some(_) => Err(Lost::Broken),
        }
    }
}

fn wait(file: &File, events: libc::c_short, deadline: Instant, now: Clock) -> Result<(), Lost> {
    let left = deadline.saturating_duration_since(now());
    if left.is_zero() {
        return Err(Lost::Late);
    }
    let mut fd = libc::pollfd {
        fd: file.as_raw_fd(),
        events,
        revents: 0,
    };
    let left = libc::timespec {
        tv_sec: left.as_secs() as libc::time_t,
        tv_nsec: left.subsec_nanos() as libc::c_long,
    };
    // Safety: one pollfd and a timespec that live through the call. What woke it, a signal
    // included, the next read or write tells.
    unsafe { libc::ppoll(&mut fd, 1, &left, std::ptr::null()) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, pipe};

    const LONG: Duration = Duration::from_secs(60);

    struct Helper {
        requests: BufReader<File>,
        replies: File,
    }

    fn ends() -> (Wire, Helper) {
        let (requests, to) = pipe().unwrap();
        let (from, replies) = pipe().unwrap();
        let helper = Helper {
            requests: BufReader::new(File::from(OwnedFd::from(requests))),
            replies: OwnedFd::from(replies).into(),
        };
        (Wire::new(to.into(), from.into()).unwrap(), helper)
    }

    fn unread(pipe: &File) -> i32 {
        let mut n = 0;
        // Safety: FIONREAD writes one int.
        assert_eq!(
            unsafe { libc::ioctl(pipe.as_raw_fd(), libc::FIONREAD, &mut n) },
            0
        );
        n
    }

    #[test]
    fn a_reader_that_stalls_costs_no_more_than_the_deadline() {
        let (mut wire, _helper) = ends();
        let line = vec![b'x'; 4 << 20];
        let deadline = Instant::now() + Duration::from_millis(50);
        assert_eq!(
            wire.send(&line, deadline, &Instant::now),
            Err(Lost::Late),
            "no pipe holds that much"
        );
        assert!(Instant::now() >= deadline);
    }

    #[test]
    fn an_answer_that_never_comes_is_late() {
        let (mut wire, _helper) = ends();
        let deadline = Instant::now() + Duration::from_millis(50);
        assert_eq!(wire.receive(deadline, &Instant::now), Err(Lost::Late));
        assert!(Instant::now() >= deadline);
    }

    #[test]
    fn a_line_in_two_pieces_is_one_line() {
        let (mut wire, mut helper) = ends();
        let from = wire.from.try_clone().unwrap();
        let helper = std::thread::spawn(move || {
            let mut request = String::new();
            helper.requests.read_line(&mut request).unwrap();
            helper.replies.write_all(b"one ").unwrap();
            while unread(&from) > 0 {
                std::thread::yield_now();
            }
            helper.replies.write_all(b"line\n").unwrap();
            request
        });
        let deadline = Instant::now() + LONG;
        wire.send(b"ask\n", deadline, &Instant::now).unwrap();
        assert_eq!(
            wire.receive(deadline, &Instant::now).unwrap(),
            b"one line\n"
        );
        assert_eq!(helper.join().unwrap(), "ask\n");
    }

    #[test]
    fn a_line_too_long_is_given_up() {
        let (mut wire, mut helper) = ends();
        let helper =
            std::thread::spawn(move || while helper.replies.write_all(&[b'x'; 4096]).is_ok() {});
        let deadline = Instant::now() + LONG;
        assert_eq!(wire.receive(deadline, &Instant::now), Err(Lost::Broken));
        assert!(wire.got.len() <= LINE_LIMIT + (16 << 10));
        drop(wire);
        helper.join().unwrap();
    }

    #[test]
    fn an_answer_just_past_the_deadline_is_not_taken() {
        let (mut wire, mut helper) = ends();
        helper.replies.write_all(b"late\n").unwrap();
        let deadline = Instant::now() + LONG;
        assert_eq!(wire.receive(deadline, &|| deadline), Err(Lost::Late));
    }

    #[test]
    fn what_nobody_asked_for_is_no_answer() {
        let (mut wire, mut helper) = ends();
        helper.replies.write_all(b"one\ntwo\n").unwrap();
        let deadline = Instant::now() + LONG;
        assert_eq!(wire.receive(deadline, &Instant::now), Err(Lost::Broken));
    }

    #[test]
    fn a_closed_pipe_is_a_helper_gone() {
        let (mut wire, helper) = ends();
        drop(helper);
        let deadline = Instant::now() + LONG;
        assert_eq!(
            wire.send(b"ask\n", deadline, &Instant::now),
            Err(Lost::Gone)
        );
        assert_eq!(wire.receive(deadline, &Instant::now), Err(Lost::Gone));
    }
}
