//! Checking the password: PAM with the session's own account, on a thread of its own (a wrong
//! password may take seconds: pam_faildelay). libpam is opened at run time, so building needs no
//! PAM headers. The service is `subline` where the system has one (tools/session/pam.d), else
//! `login`, the console's. Headless never asks PAM: a test says the password itself.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use smithay::reexports::calloop::channel;

use super::unlock::Secret;

pub enum Authenticator {
    Pam {
        service: &'static str,
        user: CString,
    },
    /// A test's stand-in: this password and no other.
    Fixed(Secret),
    /// No way to check: every password is wrong.
    Refuse,
    /// A test's stand-in for a check whose thread dies before it answers.
    Dies,
}

/// The variable a headless test gives the password in.
const TEST_PASSWORD: &str = "SUBLINE_TEST_PASSWORD";
/// Set, a headless test's check dies instead.
const TEST_DIES: &str = "SUBLINE_TEST_CHECK_DIES";

impl Authenticator {
    /// PAM for a real session; headless, the test's password or none.
    pub fn for_session(simulated: bool) -> Self {
        if simulated {
            if std::env::var_os(TEST_DIES).is_some() {
                return Self::Dies;
            }
            return std::env::var(TEST_PASSWORD)
                .map_or(Self::Refuse, |p| Self::Fixed(Secret::from_text(&p)));
        }
        let Some(user) = user() else {
            tracing::warn!("lock: no account name for this user; the lock screen cannot unlock");
            return Self::Refuse;
        };
        let service = service();
        tracing::info!(service, "lock: unlocks through PAM");
        Self::Pam { service, user }
    }

    /// Checks `secret` away from the compositor thread; whether it was right comes to `done`.
    pub fn check(&self, secret: Secret, done: channel::Sender<bool>) {
        match self {
            Self::Pam { service, user } => {
                let (service, user) = (*service, user.clone());
                let spawned = std::thread::Builder::new()
                    .name("unlock".into())
                    .spawn(move || {
                        let ok = pam_check(service, &user, &secret);
                        drop(secret);
                        let _ = done.send(ok);
                    });
                if spawned.is_err() {
                    tracing::warn!("lock: no thread to check the password on");
                }
            }
            Self::Fixed(right) => {
                let _ = done.send(right.matches(&secret));
            }
            Self::Refuse => {
                let _ = done.send(false);
            }
            Self::Dies => {
                let _ = std::thread::Builder::new()
                    .name("unlock".into())
                    .spawn(move || {
                        let _done = done;
                        panic!("a test's check dies");
                    });
            }
        }
    }
}

/// `subline` if the system has that PAM service, else `login`.
fn service() -> &'static str {
    if std::path::Path::new("/etc/pam.d").join("subline").exists() {
        "subline"
    } else {
        "login"
    }
}

fn user() -> Option<CString> {
    // Safety: getpwuid_r writes only into the buffers given.
    unsafe {
        let mut pw = std::mem::zeroed::<libc::passwd>();
        let mut buf = vec![0 as c_char; 4096];
        let mut out = std::ptr::null_mut();
        if libc::getpwuid_r(
            libc::getuid(),
            &mut pw,
            buf.as_mut_ptr(),
            buf.len(),
            &mut out,
        ) != 0
            || out.is_null()
        {
            return None;
        }
        Some(CStr::from_ptr(pw.pw_name).to_owned())
    }
}

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_MAX_NUM_MSG: c_int = 32;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type Conv = unsafe extern "C" fn(
    c_int,
    *mut *const PamMessage,
    *mut *mut PamResponse,
    *mut c_void,
) -> c_int;

#[repr(C)]
struct PamConv {
    conv: Conv,
    appdata_ptr: *mut c_void,
}

type Start =
    unsafe extern "C" fn(*const c_char, *const c_char, *const PamConv, *mut *mut c_void) -> c_int;
type Authenticate = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type End = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

/// Answers every prompt with the password; PAM frees (and pam_unix wipes) what it is given.
unsafe extern "C" fn converse(
    n: c_int,
    messages: *mut *const PamMessage,
    responses: *mut *mut PamResponse,
    data: *mut c_void,
) -> c_int {
    if !(1..=PAM_MAX_NUM_MSG).contains(&n)
        || messages.is_null()
        || responses.is_null()
        || data.is_null()
    {
        return PAM_CONV_ERR;
    }
    // Safety: PAM hands n messages and a place for the answers; `data` is the Secret given to
    // pam_start, alive for the whole call.
    unsafe {
        let secret = &*(data as *const Secret);
        let replies =
            libc::calloc(n as usize, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
        if replies.is_null() {
            return PAM_BUF_ERR;
        }
        for i in 0..n as usize {
            let message = *messages.add(i);
            match (*message).msg_style {
                PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON => {
                    let bytes = secret.bytes();
                    let copy = libc::malloc(bytes.len() + 1) as *mut u8;
                    if copy.is_null() {
                        free_replies(replies, i);
                        return PAM_BUF_ERR;
                    }
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), copy, bytes.len());
                    *copy.add(bytes.len()) = 0;
                    (*replies.add(i)).resp = copy as *mut c_char;
                }
                PAM_ERROR_MSG | PAM_TEXT_INFO => {}
                _ => {
                    free_replies(replies, i);
                    return PAM_CONV_ERR;
                }
            }
        }
        *responses = replies;
    }
    PAM_SUCCESS
}

/// The first `n` answers wiped and freed, then the array.
unsafe fn free_replies(replies: *mut PamResponse, n: usize) {
    // Safety: the caller's answers were made by malloc above, each ending in a NUL.
    unsafe {
        for i in 0..n {
            let resp = (*replies.add(i)).resp;
            if !resp.is_null() {
                let len = libc::strlen(resp);
                std::ptr::write_bytes(resp, 0, len);
                libc::free(resp as *mut c_void);
            }
        }
        libc::free(replies as *mut c_void);
    }
}

fn pam_check(service: &'static str, user: &CStr, secret: &Secret) -> bool {
    // Safety: libpam's documented calls, with the handle from pam_start ended by pam_end.
    unsafe {
        let lib = libc::dlopen(c"libpam.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if lib.is_null() {
            tracing::warn!("lock: no libpam.so.0");
            return false;
        }
        let symbol = |name: &CStr| libc::dlsym(lib, name.as_ptr());
        let (start, authenticate, end) = (
            symbol(c"pam_start"),
            symbol(c"pam_authenticate"),
            symbol(c"pam_end"),
        );
        if start.is_null() || authenticate.is_null() || end.is_null() {
            tracing::warn!("lock: libpam lacks what it should have");
            libc::dlclose(lib);
            return false;
        }
        let start: Start = std::mem::transmute(start);
        let authenticate: Authenticate = std::mem::transmute(authenticate);
        let end: End = std::mem::transmute(end);
        let conv = PamConv {
            conv: converse,
            appdata_ptr: secret as *const Secret as *mut c_void,
        };
        let service = CString::new(service).expect("no NUL");
        let mut handle = std::ptr::null_mut();
        let mut status = start(service.as_ptr(), user.as_ptr(), &conv, &mut handle);
        if status == PAM_SUCCESS {
            status = authenticate(handle, 0);
        } else {
            tracing::warn!(status, "lock: pam_start");
        }
        let ok = status == PAM_SUCCESS;
        if !handle.is_null() {
            end(handle, status);
        }
        libc::dlclose(lib);
        tracing::info!(ok, "lock: password checked");
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_answers_prompts_with_the_password_only() {
        let secret = Secret::from_text("pw");
        let prompt = PamMessage {
            msg_style: PAM_PROMPT_ECHO_OFF,
            msg: c"Password: ".as_ptr(),
        };
        let info = PamMessage {
            msg_style: PAM_TEXT_INFO,
            msg: c"hello".as_ptr(),
        };
        let mut messages = [&prompt as *const PamMessage, &info as *const PamMessage];
        let mut replies: *mut PamResponse = std::ptr::null_mut();
        // Safety: two messages and their answers, freed below as PAM would.
        unsafe {
            assert_eq!(
                converse(
                    2,
                    messages.as_mut_ptr(),
                    &mut replies,
                    &secret as *const Secret as *mut c_void
                ),
                PAM_SUCCESS
            );
            assert_eq!(CStr::from_ptr((*replies).resp).to_bytes(), b"pw");
            assert!((*replies.add(1)).resp.is_null(), "nothing for a notice");
            free_replies(replies, 2);
            let odd = PamMessage {
                msg_style: 99,
                msg: std::ptr::null(),
            };
            let mut one = [&odd as *const PamMessage];
            assert_eq!(
                converse(
                    1,
                    one.as_mut_ptr(),
                    &mut replies,
                    &secret as *const Secret as *mut c_void
                ),
                PAM_CONV_ERR
            );
            assert_eq!(
                converse(
                    0,
                    one.as_mut_ptr(),
                    &mut replies,
                    &secret as *const Secret as *mut c_void
                ),
                PAM_CONV_ERR
            );
        }
    }

    #[test]
    fn a_test_says_the_password_and_headless_never_asks_pam() {
        assert!(matches!(
            Authenticator::for_session(true),
            Authenticator::Fixed(_) | Authenticator::Refuse
        ));
    }
}
