//! Key sounds: a thread of its own with one stream to the sound server, kept open while the
//! keyboard is up and a little after, so a key is heard a buffer after it is pressed rather than
//! after a process starts and connects (pw-play took 25 ms to be running, without its buffer, on
//! a desktop). It mixes the sounds it is given; which sound and how loud is the shell's to say.
//!
//! libpulse's simple API is opened at run time (PipeWire serves it as pipewire-pulse), so the
//! build needs nothing more. Without it or without a server's socket keys are quiet. It never
//! starts a server: it connects only to a socket that is there.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

pub use subline_config::sound_pack::{RATE, Samples};
/// Written at a time: 5 ms.
const CHUNK: usize = 240;
/// The server keeps this much ahead: 20 ms.
const AHEAD: usize = 4 * CHUNK;
/// After the keyboard goes down, the stream stays this long for the last keys to finish.
const LINGER: Duration = Duration::from_secs(3);
/// Sounds at once; a burst past it drops the oldest.
const VOICES: usize = 8;

pub enum Message {
    Play {
        samples: Samples,
        gain: f32,
    },
    /// The keyboard is up (keep the stream open) or down.
    Hold(bool),
}

/// The thread; it opens the stream on the first message.
pub fn start() -> mpsc::Sender<Message> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("key sounds".into())
        .spawn(move || run(rx));
    tx
}

/// The server's socket: PULSE_SERVER as given, else the one in the runtime directory if it is
/// there. SUBLINE_SOUND_CMD set (a test's or a check's stand-in for playing) means none.
fn server() -> Option<CString> {
    if std::env::var_os("SUBLINE_SOUND_CMD").is_some() {
        return None;
    }
    if let Some(server) = std::env::var_os("PULSE_SERVER").filter(|s| !s.is_empty()) {
        return CString::new(server.into_encoded_bytes()).ok();
    }
    let socket = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("pulse/native");
    socket
        .exists()
        .then(|| CString::new(format!("unix:{}", socket.display())).ok())
        .flatten()
}

struct Voice {
    samples: Samples,
    at: usize,
    gain: f32,
}

fn run(rx: mpsc::Receiver<Message>) {
    let mut voices: Vec<Voice> = Vec::new();
    let mut held = false;
    let mut last = Instant::now();
    let mut stream: Option<Stream> = None;
    let mut tried: Option<Instant> = None;
    let mut chunk = [0f32; CHUNK];
    loop {
        let message = match &stream {
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            },
            Some(_) => match rx.try_recv() {
                Ok(m) => Some(m),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return,
            },
        };
        if let Some(message) = message {
            match message {
                Message::Play { samples, gain } => {
                    if voices.len() == VOICES {
                        voices.remove(0);
                    }
                    voices.push(Voice {
                        samples,
                        at: 0,
                        gain,
                    });
                }
                Message::Hold(on) => held = on,
            }
            last = Instant::now();
            if stream.is_none()
                && (held || !voices.is_empty())
                && tried.is_none_or(|t| t.elapsed() > Duration::from_secs(5))
            {
                tried = Some(Instant::now());
                stream = Stream::open();
                if stream.is_none() {
                    voices.clear();
                }
            }
            continue;
        }
        let Some(open) = &stream else { continue };
        if voices.is_empty() && !held && last.elapsed() > LINGER {
            stream = None;
            continue;
        }
        chunk.fill(0.0);
        for voice in &mut voices {
            let n = (voice.samples.len() - voice.at).min(CHUNK);
            for (out, s) in chunk.iter_mut().zip(&voice.samples[voice.at..voice.at + n]) {
                *out += s * voice.gain;
            }
            voice.at += n;
        }
        voices.retain(|v| v.at < v.samples.len());
        for s in &mut chunk {
            *s = s.clamp(-1.0, 1.0);
        }
        // Blocks while the server has `AHEAD` to play: this is what paces the loop.
        if let Err(err) = open.write(&chunk) {
            tracing::warn!(err, "key sounds: the stream broke");
            stream = None;
            voices.clear();
        }
    }
}

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

const PA_STREAM_PLAYBACK: c_int = 1;
const PA_SAMPLE_FLOAT32LE: c_int = 5;

type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const BufferAttr,
    *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);
type Latency = unsafe extern "C" fn(*mut c_void, *mut c_int) -> u64;
type Strerror = unsafe extern "C" fn(c_int) -> *const c_char;

/// An open playback stream of the simple API.
struct Stream {
    lib: *mut c_void,
    simple: *mut c_void,
    write: Write,
    free: Free,
    latency: Latency,
    strerror: Strerror,
}

// The stream lives and dies on the key sounds' thread; nothing else touches it.
unsafe impl Send for Stream {}

impl Stream {
    fn open() -> Option<Self> {
        let server = server()?;
        // Safety: libpulse-simple's documented calls, the library kept open as long as the stream.
        unsafe {
            let lib = libc::dlopen(
                c"libpulse-simple.so.0".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if lib.is_null() {
                tracing::info!("key sounds: no libpulse-simple.so.0, keys are quiet");
                return None;
            }
            let symbol = |name: &CStr| libc::dlsym(lib, name.as_ptr());
            let (new, write, free, latency, strerror) = (
                symbol(c"pa_simple_new"),
                symbol(c"pa_simple_write"),
                symbol(c"pa_simple_free"),
                symbol(c"pa_simple_get_latency"),
                symbol(c"pa_strerror"),
            );
            if [new, write, free, latency, strerror]
                .iter()
                .any(|s| s.is_null())
            {
                tracing::warn!("key sounds: libpulse-simple lacks what it should have");
                libc::dlclose(lib);
                return None;
            }
            let new = std::mem::transmute::<*mut c_void, New>(new);
            let latency = std::mem::transmute::<*mut c_void, Latency>(latency);
            let write = std::mem::transmute::<*mut c_void, Write>(write);
            let free = std::mem::transmute::<*mut c_void, Free>(free);
            let strerror = std::mem::transmute::<*mut c_void, Strerror>(strerror);
            let spec = SampleSpec {
                format: PA_SAMPLE_FLOAT32LE,
                rate: RATE,
                channels: 1,
            };
            let bytes = |frames: usize| (frames * size_of::<f32>()) as u32;
            let attr = BufferAttr {
                maxlength: u32::MAX,
                tlength: bytes(AHEAD),
                prebuf: u32::MAX,
                minreq: bytes(CHUNK),
                fragsize: u32::MAX,
            };
            let mut error = 0;
            let simple = new(
                server.as_ptr(),
                c"subline".as_ptr(),
                PA_STREAM_PLAYBACK,
                std::ptr::null(),
                c"Keyboard".as_ptr(),
                &spec,
                std::ptr::null(),
                &attr,
                &mut error,
            );
            if simple.is_null() {
                let why = CStr::from_ptr(strerror(error))
                    .to_string_lossy()
                    .into_owned();
                tracing::info!(why, "key sounds: no stream, keys are quiet");
                libc::dlclose(lib);
                return None;
            }
            let stream = Self {
                lib,
                simple,
                write,
                free,
                latency,
                strerror,
            };
            // Filled once so the server reports how far behind a write is heard.
            let _ = stream.write(&[0.0; AHEAD]);
            tracing::info!(latency_ms = stream.latency_ms(), "key sounds: stream open");
            Some(stream)
        }
    }

    /// How long after a write it is heard, as the server says.
    fn latency_ms(&self) -> f64 {
        let mut error = 0;
        // Safety: the stream is open.
        unsafe { (self.latency)(self.simple, &mut error) as f64 / 1000.0 }
    }

    fn write(&self, samples: &[f32]) -> Result<(), String> {
        let mut error = 0;
        // Safety: the stream is open and the slice is whole for its length in bytes.
        unsafe {
            if (self.write)(
                self.simple,
                samples.as_ptr().cast(),
                size_of_val(samples),
                &mut error,
            ) < 0
            {
                return Err(CStr::from_ptr((self.strerror)(error))
                    .to_string_lossy()
                    .into_owned());
            }
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // Safety: freed once, then the library it came from closed.
        unsafe {
            (self.free)(self.simple);
            libc::dlclose(self.lib);
        }
        tracing::debug!("key sounds: stream closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the sound server of the session the test runs in, silently: `cargo test -p subline
    /// --bin subline key_sound_stream -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn key_sound_stream() {
        let stream = Stream::open().expect("a stream to the session's server");
        let started = Instant::now();
        for _ in 0..40 {
            stream.write(&[0.0; CHUNK]).unwrap();
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        println!(
            "40 chunks of 5 ms written in {ms:.0} ms, heard {:.1} ms after a write",
            stream.latency_ms()
        );
        assert!(ms > 150.0, "the server paces the writes");
    }
}
