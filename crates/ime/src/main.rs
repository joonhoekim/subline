//! The process the conversion engines run in: mozc's server as its child, librime loaded into it.
//!
//!     subline-ime [ENGINE...]          requests on stdin, replies on stdout; those engines warmed up
//!     subline-ime --fake               the same with a made-up engine, for tests
//!     subline-ime --probe              what the installed data can do, as JSON
//!     subline-ime --forget             delete what was learned; 1 when another session is using it
//!
//! Nothing typed is ever logged.

mod converter;
mod data;
mod fake;
mod kana;
mod keys;
mod mozc;
mod probe;
mod profile;
mod rime;
mod serve;

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::ExitCode;
use subline_ime::Engine;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = match enclose() {
        Ok(out) => out,
        Err(error) => return failed(&format!("cannot set itself up: {error}")),
    };
    match args.first().map(String::as_str) {
        Some("--probe") if args.len() == 1 => print(out, &probe::probe()),
        Some("--forget") if args.len() == 1 => match profile::forget() {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => failed(&why),
        },
        first => {
            let fake = first == Some("--fake");
            let engines = args[usize::from(fake)..]
                .iter()
                .map(|name| name.parse())
                .collect::<Result<Vec<Engine>, String>>();
            match engines {
                Ok(engines) => {
                    end_with_the_parent();
                    match serve::serve(out, &engines, fake) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(why) => failed(&why),
                    }
                }
                Err(why) => failed(&why),
            }
        }
    }
}

fn failed(why: &str) -> ExitCode {
    eprintln!("subline-ime: {why}");
    ExitCode::FAILURE
}

fn print(mut out: File, probes: &[subline_ime::Probe]) -> ExitCode {
    let done = serde_json::to_string(probes)
        .map_err(std::io::Error::from)
        .and_then(|json| writeln!(out, "{json}"));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failed(&error.to_string()),
    }
}

/// Lets go of what was inherited by accident, keeps files and memory from other eyes, and gives
/// back the real stdout: an engine that prints writes to nowhere.
fn enclose() -> std::io::Result<File> {
    let null = OpenOptions::new().write(true).open("/dev/null")?;
    // Safety: plain system calls on numbers. Nothing has opened a descriptor above stderr yet but
    // `null`, which is let past.
    unsafe {
        let null = null.as_raw_fd();
        if null > 3 {
            libc::close_range(3, null as u32 - 1, 0);
        }
        libc::close_range(null as u32 + 1, u32::MAX, 0);
        libc::umask(0o077);
        // A dump would hold what was being typed.
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        let out = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        if out < 0 || libc::dup2(null, 1) < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(out))
    }
}

/// The kernel kills this process when the thread that started it ends. A parent already gone shows
/// as the end of stdin.
fn end_with_the_parent() {
    // Safety: a system call on numbers.
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
}
