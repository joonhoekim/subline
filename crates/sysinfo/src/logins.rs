//! The logins from other machines that the kernel's account of logins (/var/log/wtmp) keeps: the
//! ones that were given a terminal. A command, scp or sftp over ssh is given none and leaves
//! nothing there.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, ErrorKind},
    mem::{MaybeUninit, size_of},
    os::unix::fs::FileExt,
};

use crate::Root;

const WTMP: &str = "/var/log/wtmp";
const RECORD: usize = size_of::<libc::utmpx>();
/// Records read at once, from the end of the file back.
const CHUNK: u64 = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Logged out, or shut down with the machine, seconds since the epoch.
    At(i64),
    /// It ended, and nothing tells when: the machine went down without a word, or its terminal
    /// was given to another login.
    Untold,
    /// No record of an end: still there, or its end was never written.
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    /// The process that holds the login.
    pub pid: i32,
    pub user: String,
    /// A name or an address, as the login's server wrote it.
    pub host: String,
    /// Seconds since the epoch.
    pub since: i64,
    pub end: End,
}

impl Login {
    /// How long it lasted in seconds, where that is told.
    pub fn lasted(&self) -> Option<i64> {
        match self.end {
            End::At(at) => Some(at - self.since).filter(|s| *s >= 0),
            End::Untold | End::Open => None,
        }
    }
}

/// The last `most` logins from other machines, the newest first. An error where the file is not
/// there or cannot be read.
pub fn last(root: &Root, most: usize) -> io::Result<Vec<Login>> {
    let file = File::open(root.path(WTMP))?;
    let mut back = Back::default();
    // Whole records from the start: one cut short at the end is left out.
    let mut left = file.metadata()?.len() / RECORD as u64;
    while left > 0 && back.logins.len() < most {
        let count = left.min(CHUNK);
        left -= count;
        let mut bytes = vec![0; count as usize * RECORD];
        match file.read_exact_at(&mut bytes, left * RECORD as u64) {
            Ok(()) => {}
            // Rotated away under the reading.
            Err(err) if err.kind() == ErrorKind::UnexpectedEof => continue,
            Err(err) => return Err(err),
        }
        for bytes in bytes.rchunks_exact(RECORD) {
            back.take(&record(bytes));
        }
    }
    back.logins.truncate(most);
    Ok(back.logins)
}

fn record(bytes: &[u8]) -> libc::utmpx {
    assert_eq!(bytes.len(), RECORD);
    let mut record = MaybeUninit::<libc::utmpx>::uninit();
    // SAFETY: `bytes` is as long as the record (checked above) and apart from it, and utmpx is
    // made of integers and arrays of them alone, for which any bytes are a value.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), record.as_mut_ptr().cast(), RECORD);
        record.assume_init()
    }
}

/// The records read from the newest back: an end comes before the login it ends.
#[derive(Default)]
struct Back {
    logins: Vec<Login>,
    /// How the login next found on a terminal ended.
    ends: HashMap<String, End>,
    /// How the logins still there when the machine last went down ended.
    down: Option<End>,
}

impl Back {
    fn take(&mut self, record: &libc::utmpx) {
        let at = record.ut_tv.tv_sec as i64;
        let line = text(&record.ut_line);
        match record.ut_type {
            libc::BOOT_TIME => {
                self.ends.clear();
                self.down = Some(End::Untold);
            }
            // The other run levels come and go with the logins still there.
            libc::RUN_LVL if text(&record.ut_user) == "shutdown" => {
                self.ends.clear();
                self.down = Some(End::At(at));
            }
            libc::DEAD_PROCESS => {
                self.ends.insert(line, End::At(at));
            }
            libc::USER_PROCESS => {
                let end = self
                    .ends
                    .insert(line, End::Untold)
                    .or(self.down)
                    .unwrap_or(End::Open);
                // A terminal of this machine's own (tmux, a display) names itself as the host and
                // has no address.
                if record.ut_addr_v6 == [0; 4] {
                    return;
                }
                let end = match end {
                    End::At(ended) if ended < at => End::Untold,
                    end => end,
                };
                self.logins.push(Login {
                    pid: record.ut_pid,
                    user: text(&record.ut_user),
                    host: text(&record.ut_host),
                    since: at,
                    end,
                });
            }
            _ => {}
        }
    }
}

/// A field up to its end or its first NUL. A host is what another machine's name server says, so
/// nothing but printed characters is kept.
fn text(field: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .map(|c| *c as u8)
        .take_while(|b| *b != 0)
        .collect();
    String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Tree;

    fn field<const N: usize>(text: &str) -> [libc::c_char; N] {
        let mut field = [0; N];
        for (to, from) in field.iter_mut().zip(text.bytes()) {
            *to = from as libc::c_char;
        }
        field
    }

    fn bytes(
        kind: libc::c_short,
        pid: i32,
        line: &str,
        user: &str,
        host: &str,
        at: i64,
    ) -> Vec<u8> {
        let mut r = record(&[0; RECORD]);
        (r.ut_type, r.ut_pid) = (kind, pid);
        (r.ut_line, r.ut_user, r.ut_host) = (field(line), field(user), field(host));
        r.ut_tv.tv_sec = at as _;
        if !host.is_empty() && !host.starts_with(':') && !host.starts_with("tmux") {
            r.ut_addr_v6[0] = 1;
        }
        // SAFETY: the record was made from bytes all of which were set, so none of it, the room
        // between its fields too, is uninitialised, and it outlives the slice.
        unsafe { std::slice::from_raw_parts((&raw const r).cast::<u8>(), RECORD) }.to_vec()
    }

    fn login(pid: i32, line: &str, host: &str, at: i64) -> Vec<u8> {
        bytes(libc::USER_PROCESS, pid, line, "jh", host, at)
    }

    fn logout(pid: i32, line: &str, at: i64) -> Vec<u8> {
        bytes(libc::DEAD_PROCESS, pid, line, "", "", at)
    }

    fn boot(at: i64) -> Vec<u8> {
        bytes(libc::BOOT_TIME, 0, "~", "reboot", "", at)
    }

    fn shutdown(at: i64) -> Vec<u8> {
        bytes(libc::RUN_LVL, 0, "~", "shutdown", "", at)
    }

    fn wtmp(records: &[Vec<u8>]) -> Tree {
        let tree = Tree::new();
        tree.bytes(WTMP, &records.concat());
        tree
    }

    fn read(records: &[Vec<u8>], most: usize) -> Vec<Login> {
        last(&wtmp(records).root(), most).unwrap()
    }

    fn ends(records: &[Vec<u8>]) -> Vec<(String, End)> {
        read(records, 99)
            .into_iter()
            .map(|l| (l.host, l.end))
            .collect()
    }

    #[test]
    fn the_newest_first_with_how_long_they_lasted() {
        let logins = read(
            &[
                boot(10),
                login(7, "pts/1", "a", 100),
                login(8, "pts/2", "b", 110),
                logout(7, "pts/1", 160),
            ],
            99,
        );
        assert_eq!(
            logins[0],
            Login {
                pid: 8,
                user: "jh".into(),
                host: "b".into(),
                since: 110,
                end: End::Open
            }
        );
        assert_eq!((logins[1].lasted(), logins[0].lasted()), (Some(60), None));
        assert_eq!(logins.len(), 2);
    }

    #[test]
    fn a_login_ends_with_the_machine() {
        assert_eq!(
            ends(&[
                boot(10),
                login(1, "pts/1", "crashed", 20),
                boot(50),
                login(2, "pts/1", "shut down", 60),
                shutdown(90),
                boot(100),
                login(3, "pts/1", "there", 110),
            ]),
            [
                ("there".into(), End::Open),
                ("shut down".into(), End::At(90)),
                ("crashed".into(), End::Untold)
            ]
        );
    }

    #[test]
    fn a_terminal_given_again_ended_the_login_before() {
        assert_eq!(
            ends(&[
                login(1, "pts/1", "unwritten", 20),
                login(2, "pts/1", "tmux(1).%0", 30),
                logout(2, "pts/1", 40),
            ]),
            [("unwritten".into(), End::Untold)]
        );
    }

    #[test]
    fn a_clock_set_back_tells_no_end() {
        assert_eq!(
            ends(&[login(1, "pts/1", "a", 200), logout(1, "pts/1", 100)]),
            [("a".into(), End::Untold)]
        );
    }

    #[test]
    fn this_machines_own_terminals_are_no_logins_from_another() {
        assert!(
            read(
                &[
                    login(1, "tty1", "", 10),
                    login(2, "tty2", ":0", 20),
                    login(3, "pts/0", "tmux(12).%1", 30)
                ],
                99
            )
            .is_empty()
        );
    }

    #[test]
    fn as_many_as_asked_from_a_long_file() {
        let records: Vec<_> = (0..1000)
            .flat_map(|i| {
                [
                    login(i, "pts/1", &i.to_string(), i as i64 * 10),
                    logout(i, "pts/1", i as i64 * 10 + 5),
                ]
            })
            .collect();
        let logins = read(&records, 200);
        assert_eq!((logins.len(), logins[0].host.as_str()), (200, "999"));
        assert!(logins.iter().all(|l| l.lasted() == Some(5)));
        assert!(logins.is_sorted_by(|a, b| a.since > b.since));
        assert_eq!(
            read(&records, 9999).len(),
            1000,
            "every one, across the chunks"
        );
    }

    #[test]
    fn a_record_cut_short_or_of_noise_is_left_out() {
        let mut torn = login(2, "pts/2", "torn", 30);
        torn.truncate(RECORD / 2);
        assert_eq!(
            ends(&[login(1, "pts/1", "whole", 20), vec![0xff; RECORD], torn]),
            [("whole".into(), End::Open)]
        );
        let odd = read(&[login(1, "pts/1", "a\u{1b}[31m\nb", 20)], 9);
        assert_eq!(odd[0].host, "a[31mb");
    }

    #[test]
    fn an_empty_file_has_no_logins_and_a_missing_one_is_an_error() {
        assert_eq!(read(&[], 9), []);
        let missing = last(&Tree::new().root(), 9).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
    }
}
