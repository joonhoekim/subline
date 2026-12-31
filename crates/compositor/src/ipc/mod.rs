//! The IPC socket: clients connect, ask one line at a time and may listen to the events; a
//! client that falls too far behind is let go.

use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    rc::Rc,
};

use smithay::{
    desktop::Window,
    reexports::calloop::{
        Interest, LoopHandle, Mode, PostAction, RegistrationToken, generic::Generic,
    },
};
use subline_ipc::{
    Action, Event, PerfCommand, PresetCommand, Reply, Request, Response, SCHEMA_VERSION,
};

use crate::{
    listening::{Kept, Listening},
    state::{State, Subline, window_id},
};

mod requests;
mod shell_state;

/// Lines a client may fall behind by, past what its socket holds, before it is let go.
const BEHIND: usize = 64;

pub struct IpcServer {
    pub path: PathBuf,
    listening: Listening,
    handle: LoopHandle<'static, State>,
    subscribers: Vec<Rc<RefCell<Conn>>>,
}

/// Where the IPC socket of the compositor on Wayland display `wayland` is.
pub fn path_for(wayland: &str) -> PathBuf {
    subline_ipc::socket_dir().join(name_for(wayland))
}

fn name_for(wayland: &str) -> String {
    subline_ipc::SocketName {
        wayland: wayland.to_owned(),
        pid: std::process::id(),
    }
    .file_name()
}

impl IpcServer {
    pub fn start(
        handle: &LoopHandle<'static, State>,
        wayland_socket: &str,
    ) -> std::io::Result<Self> {
        let dir = subline_ipc::socket_dir();
        // Sockets left by sessions that were killed: the pid in the name is gone.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if let Some(name) = subline_ipc::SocketName::parse(&entry.file_name().to_string_lossy())
                && !std::path::Path::new("/proc")
                    .join(name.pid.to_string())
                    .exists()
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let path = dir.join(name_for(wayland_socket));
        let listening = Listening::at(path.clone(), crate::restart::passed_ipc())?;

        let client_handle = handle.clone();
        handle
            .insert_source(listening.source()?, move |_, listener, _| {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => accept(&client_handle, stream),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => tracing::warn!(%e, "ipc accept"),
                    }
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| e.error)?;

        Ok(Self {
            path,
            listening,
            handle: handle.clone(),
            subscribers: Vec::new(),
        })
    }

    /// It listens on the socket the image before passed on.
    pub fn passed(&self) -> bool {
        self.listening.passed
    }

    /// The socket for the image after this one, its file left where it is.
    pub fn keep(self) -> Option<Kept> {
        self.listening.keep()
    }

    /// Someone listens to the events.
    pub fn heard(&self) -> bool {
        !self.subscribers.is_empty()
    }

    pub fn broadcast(&mut self, event: &Event) {
        let mut line = serde_json::to_vec(event).unwrap();
        line.push(b'\n');
        let handle = &self.handle;
        self.subscribers
            .retain(|conn| send(handle, conn, line.clone()));
    }
}

/// Lines waiting for a client to read them, written as its socket takes them.
#[derive(Default)]
struct Outbox {
    lines: VecDeque<Vec<u8>>,
    /// Of the first line.
    written: usize,
}

impl Outbox {
    /// Writes as much as the socket takes without waiting.
    fn flush(&mut self, mut to: impl Write) -> io::Result<()> {
        while let Some(line) = self.lines.front() {
            match to.write(&line[self.written..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.written += n;
                    if self.written == line.len() {
                        self.lines.pop_front();
                        self.written = 0;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Queues `line` and writes what it can; an error when the client is gone or too far behind.
    fn send(&mut self, to: impl Write, line: Vec<u8>) -> io::Result<()> {
        self.lines.push_back(line);
        self.flush(to)?;
        if self.lines.len() > BEHIND {
            return Err(io::Error::other("the client does not read"));
        }
        Ok(())
    }
}

struct Conn {
    stream: UnixStream,
    outbox: Outbox,
    /// Waiting for the socket to take more.
    writer: Option<RegistrationToken>,
    gone: bool,
}

impl Conn {
    fn new(stream: &UnixStream) -> io::Result<Rc<RefCell<Self>>> {
        Ok(Rc::new(RefCell::new(Self {
            stream: stream.try_clone()?,
            outbox: Outbox::default(),
            writer: None,
            gone: false,
        })))
    }

    fn end(&mut self) {
        self.gone = true;
        self.outbox = Outbox::default();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Sends a line without waiting on the client; false once the client is let go.
fn send<D: 'static>(
    handle: &LoopHandle<'static, D>,
    conn: &Rc<RefCell<Conn>>,
    line: Vec<u8>,
) -> bool {
    let mut c = conn.borrow_mut();
    if c.gone {
        return false;
    }
    let Conn { stream, outbox, .. } = &mut *c;
    if let Err(err) = outbox.send(&*stream, line) {
        tracing::debug!(%err, "ipc client let go");
        if let Some(token) = c.writer.take() {
            handle.remove(token);
        }
        c.end();
        return false;
    }
    if !c.outbox.lines.is_empty() && c.writer.is_none() {
        let Ok(fd) = c.stream.try_clone() else {
            c.end();
            return false;
        };
        let weak = Rc::downgrade(conn);
        let token = handle.insert_source(
            Generic::new(fd, Interest::WRITE, Mode::Level),
            move |_, _, _| {
                let Some(conn) = weak.upgrade() else {
                    return Ok(PostAction::Remove);
                };
                let mut c = conn.borrow_mut();
                let Conn { stream, outbox, .. } = &mut *c;
                let result = outbox.flush(&*stream);
                if result.is_ok() && !c.outbox.lines.is_empty() {
                    return Ok(PostAction::Continue);
                }
                c.writer = None;
                if result.is_err() {
                    c.end();
                }
                Ok(PostAction::Remove)
            },
        );
        match token {
            Ok(token) => c.writer = Some(token),
            Err(_) => {
                c.end();
                return false;
            }
        }
    }
    true
}

fn accept(handle: &LoopHandle<'static, State>, stream: UnixStream) {
    let conn = match stream
        .set_nonblocking(true)
        .and_then(|()| Conn::new(&stream))
    {
        Ok(conn) => conn,
        Err(e) => return tracing::warn!(%e, "ipc client"),
    };
    let writer = handle.clone();
    let mut buf = Vec::new();
    let who = Rc::as_ptr(&conn) as usize;
    let result = handle.insert_source(
        Generic::new(stream, Interest::READ, Mode::Level),
        move |_, stream, state| {
            let mut chunk = [0; 4096];
            let n = match (&**stream).read(&mut chunk) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                    return Ok(PostAction::Continue);
                }
                Ok(0) | Err(_) => {
                    state.chooser_gone(who);
                    return Ok(PostAction::Remove);
                }
                Ok(n) => n,
            };
            buf.extend_from_slice(&chunk[..n]);
            while let Some(end) = buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buf.drain(..=end).collect();
                let reply: Reply = match serde_json::from_slice::<Request>(&line) {
                    Ok(Request::EventStream) => {
                        if let Some(ipc) = &mut state.ipc
                            && !ipc.subscribers.iter().any(|c| Rc::ptr_eq(c, &conn))
                        {
                            let first = ipc.subscribers.is_empty();
                            ipc.subscribers.push(conn.clone());
                            if first {
                                state.windows_told_from_now();
                            }
                        }
                        Ok(Response::Handled)
                    }
                    // Answered once the person picks.
                    Ok(Request::ChooseShare { displays, windows }) => {
                        let (writer, conn) = (writer.clone(), conn.clone());
                        let answer = Box::new(move |target| {
                            let mut out =
                                serde_json::to_vec(&Reply::Ok(Response::Chosen(target))).unwrap();
                            out.push(b'\n');
                            send(&writer, &conn, out);
                        });
                        match state.chooser_open(displays, windows, answer, who) {
                            Ok(()) => continue,
                            Err(e) => Err(e),
                        }
                    }
                    Ok(Request::Preset(PresetCommand::Save { name, grid })) => {
                        let (writer, conn) = (writer.clone(), conn.clone());
                        let saved = Box::new(move |_: &mut crate::state::Subline, result| {
                            let reply: Reply = match result {
                                Ok(name) => Ok(Response::Presets(vec![name])),
                                Err(err) => Err(err),
                            };
                            let mut out = serde_json::to_vec(&reply).unwrap();
                            out.push(b'\n');
                            send(&writer, &conn, out);
                        });
                        match state.preset_save(name, grid, saved) {
                            Ok(()) => continue,
                            Err(e) => Err(e),
                        }
                    }
                    Ok(Request::ForgetTyping) => {
                        let (writer, conn) = (writer.clone(), conn.clone());
                        state.engines_forget(Box::new(move |result| {
                            let reply: Reply = result.map(|()| Response::Handled);
                            let mut out = serde_json::to_vec(&reply).unwrap();
                            out.push(b'\n');
                            send(&writer, &conn, out);
                        }));
                        continue;
                    }
                    Ok(Request::PickColor) => {
                        let (writer, conn) = (writer.clone(), conn.clone());
                        let answer = Box::new(move |color| {
                            let mut out =
                                serde_json::to_vec(&Reply::Ok(Response::Color(color))).unwrap();
                            out.push(b'\n');
                            send(&writer, &conn, out);
                        });
                        match state.picker_open(Some(answer)) {
                            Ok(()) => continue,
                            Err(e) => Err(e),
                        }
                    }
                    Ok(request) => state.handle_request(request),
                    Err(e) => Err(format!("bad request: {e}")),
                };
                let mut out = serde_json::to_vec(&reply).unwrap();
                out.push(b'\n');
                if !send(&writer, &conn, out) {
                    return Ok(PostAction::Remove);
                }
            }
            Ok(PostAction::Continue)
        },
    );
    if let Err(e) = result {
        tracing::warn!(error = %e.error, "ipc client source");
    }
}

impl Subline {
    pub fn emit(&mut self, event: Event) {
        if let Some(ipc) = &mut self.ipc {
            ipc.broadcast(&event);
        }
    }
}

pub fn ipc_window(window: &Window) -> subline_ipc::Window {
    subline_ipc::Window {
        id: window_id(window),
        floating: crate::floating::is_floating(window),
        app_id: crate::state::window_app_id(window),
        title: crate::state::window_title(window),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use smithay::reexports::calloop::EventLoop;

    use super::*;

    #[test]
    fn a_client_that_never_reads_is_let_go_without_waiting() {
        let mut event_loop: EventLoop<()> = EventLoop::try_new().unwrap();
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let conn = Conn::new(&ours).unwrap();
        let line = vec![b'x'; 200];
        let start = Instant::now();
        let mut sent = 0;
        while send(&event_loop.handle(), &conn, line.clone()) {
            sent += 1;
            assert!(sent < 1_000_000, "never let go");
        }
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{:?}",
            start.elapsed()
        );
        assert!(sent > BEHIND, "the socket holds some");
        assert!(
            !send(&event_loop.handle(), &conn, line.clone()),
            "stays gone"
        );
        event_loop.dispatch(Some(Duration::ZERO), &mut ()).unwrap();
        drop(ours);
        theirs
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).unwrap();
        assert!(
            got.len() >= (sent - BEHIND) * line.len(),
            "what the socket took, then the end"
        );
    }

    #[test]
    fn a_slow_reader_gets_every_line_in_order() {
        let mut event_loop: EventLoop<()> = EventLoop::try_new().unwrap();
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let conn = Conn::new(&ours).unwrap();
        let reader = std::thread::spawn(move || {
            let mut lines = std::io::BufRead::lines(std::io::BufReader::new(theirs));
            let mut n = 0;
            while let Some(Ok(line)) = lines.next() {
                assert_eq!(line, format!("{n:0>4000}"));
                n += 1;
                if n % 100 == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            n
        });
        let total = 2000;
        for n in 0..total {
            assert!(
                send(
                    &event_loop.handle(),
                    &conn,
                    format!("{n:0>4000}\n").into_bytes()
                ),
                "line {n}"
            );
            while conn.borrow().outbox.lines.len() > BEHIND / 2 {
                event_loop
                    .dispatch(Some(Duration::from_millis(100)), &mut ())
                    .unwrap();
            }
        }
        while conn.borrow().writer.is_some() {
            event_loop
                .dispatch(Some(Duration::from_millis(100)), &mut ())
                .unwrap();
        }
        assert!(conn.borrow().outbox.lines.is_empty());
        drop(conn);
        drop(ours);
        assert_eq!(reader.join().unwrap(), total);
    }
}
