//! The part of librime's C interface (rime_api.h) that is used, read from the table of functions
//! the library gives: members are only ever added to its end, and it says how long it is.

use std::ffi::{c_char, c_int, c_void};

pub type Session = usize;

#[repr(C)]
pub struct Traits {
    pub data_size: c_int,
    pub shared_data_dir: *const c_char,
    pub user_data_dir: *const c_char,
    pub distribution_name: *const c_char,
    pub distribution_code_name: *const c_char,
    pub distribution_version: *const c_char,
    pub app_name: *const c_char,
    pub modules: *const *const c_char,
    pub min_log_level: c_int,
    pub log_dir: *const c_char,
    pub prebuilt_data_dir: *const c_char,
    pub staging_dir: *const c_char,
}

#[repr(C)]
pub struct Commit {
    pub data_size: c_int,
    pub text: *mut c_char,
}

#[repr(C)]
pub struct Composition {
    pub length: c_int,
    pub cursor_pos: c_int,
    pub sel_start: c_int,
    pub sel_end: c_int,
    pub preedit: *mut c_char,
}

#[repr(C)]
pub struct Candidate {
    pub text: *mut c_char,
    pub comment: *mut c_char,
    pub reserved: *mut c_void,
}

#[repr(C)]
pub struct Menu {
    pub page_size: c_int,
    pub page_no: c_int,
    pub is_last_page: c_int,
    pub highlighted_candidate_index: c_int,
    pub num_candidates: c_int,
    pub candidates: *mut Candidate,
    pub select_keys: *mut c_char,
}

#[repr(C)]
pub struct Context {
    pub data_size: c_int,
    pub composition: Composition,
    pub menu: Menu,
    pub commit_text_preview: *mut c_char,
    pub select_labels: *mut *mut c_char,
}

#[repr(C)]
pub struct CandidateIterator {
    pub ptr: *mut c_void,
    pub index: c_int,
    pub candidate: Candidate,
}

/// A structure as rime_api.h's RIME_STRUCT makes it: zeroes, and its size but for the first member.
macro_rules! rime_struct {
    ($type:ty) => {{
        // Safety: numbers and pointers alone, for which zeroes are a value.
        let mut value: $type = unsafe { std::mem::zeroed() };
        value.data_size = (size_of::<$type>() - size_of::<c_int>()) as c_int;
        value
    }};
}

impl Traits {
    pub fn new() -> Traits {
        rime_struct!(Traits)
    }
}

impl Commit {
    pub fn new() -> Commit {
        rime_struct!(Commit)
    }
}

impl Context {
    pub fn new() -> Context {
        rime_struct!(Context)
    }
}

macro_rules! calls {
    ($($name:ident = $at:literal ($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        /// The functions, each at its place in the table.
        pub struct Calls {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        impl Calls {
            /// None when the library is too old to have them all.
            ///
            /// # Safety
            /// `table` is what `rime_get_api` returned.
            pub unsafe fn read(table: *const c_int) -> Option<Calls> {
                if table.is_null() {
                    return None;
                }
                // Safety: the table starts with its size but for that number itself, and holds
                // pointers from the next multiple of a pointer's size on.
                unsafe {
                    let size = *table as usize + size_of::<c_int>();
                    let members = table.cast::<*const c_void>().add(1);
                    let member = |at: usize| {
                        let there = (at + 2) * size_of::<*const c_void>() <= size;
                        there.then(|| *members.add(at)).filter(|call| !call.is_null())
                    };
                    Some(Calls {
                        $($name: std::mem::transmute::<
                            *const c_void,
                            unsafe extern "C" fn($($arg),*) $(-> $ret)?,
                        >(member($at)?),)*
                    })
                }
            }
        }
    };
}

calls! {
    setup = 0 (*mut Traits);
    initialize = 2 (*mut Traits);
    finalize = 3 ();
    create_session = 13 () -> Session;
    destroy_session = 15 (Session) -> c_int;
    process_key = 18 (Session, c_int, c_int) -> c_int;
    commit_composition = 19 (Session) -> c_int;
    clear_composition = 20 (Session);
    get_commit = 21 (Session, *mut Commit) -> c_int;
    free_commit = 22 (*mut Commit) -> c_int;
    get_context = 23 (Session, *mut Context) -> c_int;
    free_context = 24 (*mut Context) -> c_int;
    set_option = 27 (Session, *const c_char, c_int);
    get_current_schema = 33 (Session, *mut c_char, usize) -> c_int;
    select_schema = 34 (Session, *const c_char) -> c_int;
    get_input = 69 (Session) -> *const c_char;
    get_caret_pos = 70 (Session) -> usize;
    select_candidate = 71 (Session, usize) -> c_int;
    candidate_list_begin = 75 (Session, *mut CandidateIterator) -> c_int;
    candidate_list_next = 76 (*mut CandidateIterator) -> c_int;
    candidate_list_end = 77 (*mut CandidateIterator);
}
