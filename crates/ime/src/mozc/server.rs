//! `mozc_server` as a child, and its protocol: a connection to an abstract socket for each
//! request, protobuf both ways, ended by closing.

use super::proto::commands::{Input, Output, input::CommandType};
use super::proto::ipc::IpcPathInfo;
use crate::converter::Fault;
use crate::profile::Profile;
use prost::Message;
use std::io::{Error, Read, Write};
use std::net::Shutdown;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const START: Duration = Duration::from_secs(8);
/// The compositor gives up long before.
const ANSWER: Duration = Duration::from_secs(5);
const LEAVE: Duration = Duration::from_secs(2);
const REPLY_LIMIT: u64 = 8 << 20;

pub struct Server {
    child: Child,
    address: SocketAddr,
}

impl Server {
    pub fn start(program: &Path, profile: &Profile) -> Result<Server, Fault> {
        if !program.exists() {
            return Err(Fault::Refused("mozc is not installed".into()));
        }
        let cannot = |error: Error| Fault::Refused(format!("mozc does not start: {error}"));
        let dir = profile.engine_dir(crate::profile::MOZC).map_err(cannot)?;
        // One left by a server that was killed may name the very process that starts now.
        let info = dir.join(".session.ipc");
        let _ = std::fs::remove_file(&info);

        let lock = profile.lock_fd();
        let parent = std::process::id() as i32;
        let mut command = Command::new(program);
        // mozc keeps its things in $HOME/.mozc or in $XDG_CONFIG_HOME/mozc.
        command
            .env_clear()
            .env("HOME", profile.dir())
            .env("XDG_CONFIG_HOME", profile.dir())
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Safety: only system calls between fork and exec. The setting is the child's own, not
        // inherited from this process, and outlives the exec.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0
                    || libc::fcntl(lock, libc::F_SETFD, 0) < 0
                {
                    return Err(Error::last_os_error());
                }
                if libc::getppid() != parent {
                    return Err(Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            })
        };
        let mut child = command.spawn().map_err(cannot)?;
        match address(&info, &mut child) {
            Ok(address) => Ok(Server { child, address }),
            Err(why) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(Fault::Refused(why))
            }
        }
    }

    pub fn ask(&mut self, input: &Input) -> Result<Output, Fault> {
        let exchange = || -> std::io::Result<Output> {
            let mut socket = UnixStream::connect_addr(&self.address)?;
            socket.set_read_timeout(Some(ANSWER))?;
            socket.set_write_timeout(Some(ANSWER))?;
            socket.write_all(&input.encode_to_vec())?;
            socket.shutdown(Shutdown::Write)?;
            let mut reply = Vec::new();
            socket.take(REPLY_LIMIT).read_to_end(&mut reply)?;
            Output::decode(reply.as_slice()).map_err(Error::other)
        };
        exchange().map_err(|error| Fault::Dead(format!("mozc does not answer: {error}")))
    }
}

impl Drop for Server {
    /// The server writes down what it learned before it ends.
    fn drop(&mut self) {
        let asked = self.ask(&Input {
            r#type: CommandType::Shutdown as i32,
            ..Input::default()
        });
        let until = Instant::now() + LEAVE;
        while asked.is_ok() && Instant::now() < until {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Waits until the server says where it listens.
fn address(info: &Path, child: &mut Child) -> Result<SocketAddr, String> {
    let until = Instant::now() + START;
    while Instant::now() < until {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("mozc ended as it started: {status}"));
        }
        let told = std::fs::read(info)
            .ok()
            .and_then(|bytes| IpcPathInfo::decode(bytes.as_slice()).ok())
            .filter(|told| told.process_id == Some(child.id()));
        if let Some(key) = told.and_then(|told| told.key) {
            let address = SocketAddr::from_abstract_name(format!("tmp/.mozc.{key}.session"))
                .map_err(|error| error.to_string())?;
            if UnixStream::connect_addr(&address).is_ok() {
                return Ok(address);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err("mozc did not start in time".into())
}
