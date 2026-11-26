use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

use crate::{Event, Reply, Request};

pub const SCHEMA_VERSION: u32 = 1;
pub const SOCKET_ENV: &str = "SUBLINE_SOCKET";

/// How long a reply may take before the asker gives up on the compositor.
const REPLY_WITHIN: Duration = Duration::from_secs(10);

pub struct Socket {
    stream: BufReader<UnixStream>,
}

impl Socket {
    pub fn connect() -> io::Result<Self> {
        Self::connect_to(socket_path()?)
    }

    pub fn connect_to(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            stream: BufReader::new(UnixStream::connect(path)?),
        })
    }

    pub fn send(&mut self, request: &Request) -> io::Result<Reply> {
        self.send_within(request, Some(REPLY_WITHIN))
    }

    /// `send`, waiting for the reply as long as it takes (none: for ever): a person's answer.
    pub fn send_within(
        &mut self,
        request: &Request,
        within: Option<Duration>,
    ) -> io::Result<Reply> {
        self.exchange(request, within)
    }

    /// The reply as JSON, to tell a field the compositor sent from one this side would default.
    pub fn send_raw(&mut self, request: &Request) -> io::Result<serde_json::Value> {
        self.exchange(request, Some(REPLY_WITHIN))
    }

    fn exchange<T: for<'de> Deserialize<'de>>(
        &mut self,
        request: &Request,
        within: Option<Duration>,
    ) -> io::Result<T> {
        let mut line = serde_json::to_string(request)?;
        line.push('\n');
        let stream = self.stream.get_mut();
        stream.set_write_timeout(Some(REPLY_WITHIN))?;
        stream.set_read_timeout(within)?;
        stream.write_all(line.as_bytes())?;
        let reply = self.read_line();
        self.stream.get_mut().set_read_timeout(None)?;
        reply
    }

    pub fn read_event(&mut self) -> io::Result<Event> {
        self.read_line()
    }

    fn read_line<T: for<'de> Deserialize<'de>>(&mut self) -> io::Result<T> {
        let mut line = String::new();
        if self.stream.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(serde_json::from_str(&line)?)
    }
}

/// The socket `connect` would use.
pub fn socket_path() -> io::Result<PathBuf> {
    match env::var_os(SOCKET_ENV) {
        Some(path) => Ok(PathBuf::from(path)),
        None => newest_socket(),
    }
}

pub fn socket_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}

/// A compositor's socket in [`socket_dir`]: `subline.<wayland display>.<pid>.sock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketName {
    pub wayland: String,
    pub pid: u32,
}

impl SocketName {
    pub fn file_name(&self) -> String {
        format!("subline.{}.{}.sock", self.wayland, self.pid)
    }

    pub fn parse(file_name: &str) -> Option<Self> {
        let (wayland, pid) = file_name
            .strip_prefix("subline.")?
            .strip_suffix(".sock")?
            .rsplit_once('.')?;
        Some(Self {
            wayland: wayland.to_owned(),
            pid: pid.parse().ok()?,
        })
    }
}

/// Lets a shell outside the session (e.g. an agent over SSH) find the running compositor.
pub fn newest_socket() -> io::Result<PathBuf> {
    fs::read_dir(socket_dir())?
        .filter_map(Result::ok)
        .filter(|e| SocketName::parse(&e.file_name().to_string_lossy()).is_some())
        .filter(|e| UnixStream::connect(e.path()).is_ok())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{SOCKET_ENV} unset and no live subline socket"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names_are_read_back() {
        let name = SocketName {
            wayland: "wayland-1".into(),
            pid: 4242,
        };
        assert_eq!(name.file_name(), "subline.wayland-1.4242.sock");
        assert_eq!(SocketName::parse(&name.file_name()), Some(name));
        assert_eq!(
            SocketName::parse(".subline.wayland-1.4242.sock"),
            None,
            "one still being bound"
        );
        assert_eq!(SocketName::parse("subline.wayland-1.sock"), None);
    }
}
