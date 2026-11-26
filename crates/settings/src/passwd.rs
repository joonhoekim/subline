//! Changing one's own password the way a terminal does: `passwd` on a pseudo-terminal, answering
//! its prompts. PAM checks the current password and the new one's strength itself, and nothing
//! needs administrator rights. AccountsService's SetPassword would want an administrator and a
//! hash made here.

use std::{
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use subline_i18n::tr;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Changed,
    WrongCurrent,
    /// The new password was refused, with passwd's reason.
    Rejected(String),
    Failed(String),
}

#[derive(Debug, PartialEq)]
enum Prompt {
    Current,
    New,
    Again,
}

/// The prompt the output ends with, as passwd and PAM ask in the C locale.
fn prompt(tail: &str) -> Option<Prompt> {
    let last = tail
        .trim_end()
        .rsplit(['\n', '\r'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if !last.ends_with(':') || !last.contains("password") {
        return None;
    }
    if last.contains("current")
        || last.contains("old")
        || last.starts_with("password")
        || last.contains("(current)")
    {
        Some(Prompt::Current)
    } else if last.contains("retype") || last.contains("re-enter") || last.contains("again") {
        Some(Prompt::Again)
    } else if last.contains("new") {
        Some(Prompt::New)
    } else {
        None
    }
}

/// What passwd said before asking again: the reason it gave, without its name.
fn reason(text: &str) -> String {
    text.lines()
        .map(|l| l.trim().trim_start_matches("passwd:").trim())
        .filter(|l| !l.is_empty() && prompt(l).is_none())
        .last()
        .map_or_else(|| tr!("users-password-rejected"), str::to_owned)
}

/// How a run that ended by itself went; `answered_new` tells a refused current password from a
/// failure after the new one was given, which passwd reports with the same words.
fn classify(output: &str, success: bool, answered_new: bool) -> Outcome {
    let lower = output.to_lowercase();
    if success {
        Outcome::Changed
    } else if !answered_new
        && (lower.contains("authentication token manipulation error")
            || lower.contains("authentication failure"))
    {
        Outcome::WrongCurrent
    } else if lower.contains("bad password") || lower.contains("maximum number of retries") {
        Outcome::Rejected(reason(output))
    } else {
        Outcome::Failed(reason(output))
    }
}

fn pty() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave) = (0, 0);
    let r = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if r != 0 {
        return Err(std::io::Error::last_os_error());
    }
    unsafe {
        libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
        Ok((OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)))
    }
}

/// Runs `program` (passwd) and answers it. Blocks for as long as it takes, a minute at most.
pub fn change(program: &[&str], current: &str, new: &str) -> Outcome {
    match run(program, current, new) {
        Ok(outcome) => outcome,
        Err(err) => Outcome::Failed(err.to_string()),
    }
}

fn run(program: &[&str], current: &str, new: &str) -> std::io::Result<Outcome> {
    let (master, slave) = pty()?;
    let mut command = Command::new(program[0]);
    command
        .args(&program[1..])
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C");
    command
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave.try_clone()?));
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    drop(slave);
    unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let mut tty = File::from(master);
    let mut output = String::new();
    let mut since = 0;
    let (mut asked_current, mut asked_new, mut asked_again) = (false, false, false);
    let start = Instant::now();
    let mut buf = [0u8; 1024];
    let outcome = loop {
        if start.elapsed() > Duration::from_secs(60) {
            break Some(Outcome::Failed(tr!("users-passwd-silent")));
        }
        match tty.read(&mut buf) {
            Ok(0) => break None,
            Ok(n) => output.push_str(&String::from_utf8_lossy(&buf[..n])),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if let Ok(Some(_)) = child.try_wait() {
                    // Whatever is still buffered comes on the next read, then EIO.
                    match tty.read(&mut buf) {
                        Ok(n) if n > 0 => output.push_str(&String::from_utf8_lossy(&buf[..n])),
                        _ => break None,
                    }
                    continue;
                }
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            // EIO: the other end closed.
            Err(_) => break None,
        }
        let Some(p) = prompt(&output[since..]) else {
            continue;
        };
        let answer = match p {
            Prompt::Current if !asked_current && !asked_new => {
                asked_current = true;
                current
            }
            Prompt::Current => break Some(Outcome::WrongCurrent),
            Prompt::New if !asked_new => {
                asked_new = true;
                new
            }
            Prompt::Again if asked_new && !asked_again => {
                asked_again = true;
                new
            }
            Prompt::New | Prompt::Again => break Some(Outcome::Rejected(reason(&output[since..]))),
        };
        since = output.len();
        tty.write_all(answer.as_bytes())?;
        tty.write_all(b"\n")?;
    };
    if outcome.is_some() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    Ok(outcome.unwrap_or_else(|| classify(&output, status.success(), asked_new)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A passwd look-alike: current password "old", wants at least 8 characters.
    const FAKE: &str = r#"
stty -echo 2>/dev/null
printf 'Changing password for test.\nCurrent password: '
read cur
echo
if [ "$cur" != old ]; then echo 'passwd: Authentication token manipulation error'; echo 'passwd: password unchanged'; exit 10; fi
printf 'New password: '
read new
echo
while [ ${#new} -lt 8 ]; do
  echo 'BAD PASSWORD: The password is shorter than 8 characters'
  printf 'New password: '
  read new
  echo
done
printf 'Retype new password: '
read again
echo
if [ "$new" != "$again" ]; then echo 'Sorry, passwords do not match.'; echo 'passwd: Authentication token manipulation error'; exit 10; fi
echo 'passwd: password updated successfully'
"#;

    fn fake(current: &str, new: &str) -> Outcome {
        change(&["sh", "-c", FAKE], current, new)
    }

    #[test]
    fn prompts() {
        assert_eq!(
            prompt("Changing password for x.\nCurrent password: "),
            Some(Prompt::Current)
        );
        assert_eq!(prompt("(current) UNIX password: "), Some(Prompt::Current));
        assert_eq!(prompt("New password: "), Some(Prompt::New));
        assert_eq!(prompt("Retype new password: "), Some(Prompt::Again));
        assert_eq!(prompt("passwd: password updated successfully\n"), None);
    }

    #[test]
    fn through_a_pty() {
        assert_eq!(fake("old", "long enough"), Outcome::Changed);
        assert_eq!(fake("wrong", "long enough"), Outcome::WrongCurrent);
        assert_eq!(
            fake("old", "short"),
            Outcome::Rejected("BAD PASSWORD: The password is shorter than 8 characters".into())
        );
    }

    #[test]
    fn outcomes_from_output() {
        assert_eq!(
            classify("passwd: password updated successfully", true, true),
            Outcome::Changed
        );
        let refused = "passwd: Authentication token manipulation error\npasswd: password unchanged";
        assert_eq!(classify(refused, false, false), Outcome::WrongCurrent);
        assert_eq!(
            classify(refused, false, true),
            Outcome::Failed("password unchanged".into())
        );
        assert_eq!(
            classify(
                "passwd: Have exhausted maximum number of retries for service\n",
                false,
                true
            ),
            Outcome::Rejected("Have exhausted maximum number of retries for service".into())
        );
        assert!(matches!(
            classify("something odd", false, true),
            Outcome::Failed(_)
        ));
    }
}
