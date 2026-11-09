//! subline-tts: text on stdin, WAV out, Supertonic 3 on the NPU or the CPU.
//!
//! Usage: subline-tts [--serve | --out FILE] [--lang LANG|auto] [--voice F1] [--speed 1.05] [--steps 8] [--seed N] [--backend auto|htp|cpu] [--timing]
//! Defaults follow nautice's TTS command contract: `NAUTICE_TTS_OUT`, `NAUTICE_TTS_LANG`, `NAUTICE_TTS_RATE`,
//! `NAUTICE_TTS_VOICE` (F1–F5, M1–M5).
//! Data comes from `SUBLINE_VOICE_DIR` (default `~/.local/share/subline/voice`). Exit status 2 means
//! the language is not supported, so a caller can fall back to another engine. `auto` takes the
//! NPU when there are HTP contexts (`supertonic-3/htp`) and the build has QNN, else the CPU, which
//! opens ONNX Runtime from `ORT_DYLIB_PATH` (default `libonnxruntime.so`).
//!
//! `--serve` loads the models once and then reads one JSON request per stdin line,
//! `{"text":…,"out":"/path.wav","lang":"ko"?,"voice":"F1"?,"speed":1.05?}`, answering each in order
//! with one stdout line, `{"ok":true,"out":…,"secs":…,"audio":…}` (`secs` synthesis wall time,
//! `audio` its length) or `{"ok":false,"error":…}`. The other options give the defaults. It exits
//! when stdin closes or on SIGTERM/SIGINT/SIGHUP, after freeing the NPU.

use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    process::exit,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};
use subline_voice::{
    htp,
    supertonic::{Backend, Supertonic, Voice},
    text, wav,
};

fn main() {
    let mut out = env::var("NAUTICE_TTS_OUT").ok();
    let mut lang = env::var("NAUTICE_TTS_LANG").ok().filter(|l| !l.is_empty()).unwrap_or_else(|| "auto".into());
    let mut voice = env::var("NAUTICE_TTS_VOICE").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "F1".into());
    let rate: f32 = env::var("NAUTICE_TTS_RATE").ok().and_then(|r| r.parse().ok()).unwrap_or(1.0);
    let mut speed = 1.05 * rate;
    let mut steps = 8;
    let mut seed = 0;
    let mut timing = false;
    let mut backend = "auto".to_owned();
    let mut serve = false;
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage(&format!("{a} needs a value")));
        match a.as_str() {
            "--out" => out = Some(val()),
            "--lang" => lang = val(),
            "--voice" => voice = val(),
            "--speed" => speed = val().parse().unwrap_or_else(|_| usage("bad --speed")),
            "--steps" => steps = val().parse().unwrap_or_else(|_| usage("bad --steps")),
            "--seed" => seed = val().parse().unwrap_or_else(|_| usage("bad --seed")),
            "--backend" => backend = val(),
            "--timing" => timing = true,
            "--serve" => serve = true,
            _ => usage(&format!("unknown argument {a}")),
        }
    }
    if serve {
        let signals = block_signals();
        let answers = claim_stdout();
        let tts = open(&backend);
        exit(serve_lines(tts, signals, answers, Defaults { lang, voice, speed, steps, seed, timing }));
    }
    let out = out.unwrap_or_else(|| usage("no --out and no NAUTICE_TTS_OUT"));
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap_or_else(|e| fail(&format!("stdin: {e}")));
    if lang == "auto" {
        lang = text::guess_lang(&input).to_owned();
    }
    if !text::LANGS.contains(&lang.as_str()) {
        eprintln!("subline-tts: language {lang} is not supported");
        exit(2);
    }
    let start = Instant::now();
    let mut tts = open(&backend);
    let style = tts.voice(&voice).unwrap_or_else(|e| fail(&e.to_string()));
    let samples = synth(&mut tts, &input, &lang, &style, steps, speed, seed).unwrap_or_else(|e| fail(&e));
    write(&tts, &samples, &out).unwrap_or_else(|e| fail(&e));
    if timing {
        report(&tts, &samples, start);
    }
}

fn open(backend: &str) -> Supertonic {
    let data = env::var_os("SUBLINE_VOICE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share/subline/voice"));
    // SAFETY: no other thread reads the environment yet (serve's threads never do).
    unsafe { htp::set_dsp_path(&data.join("qnn/dsp")) };
    let model = data.join("supertonic-3");
    let backend = match backend {
        "htp" => true,
        "cpu" => false,
        "auto" => htp::AVAILABLE && model.join("htp").is_dir(),
        _ => usage("bad --backend"),
    };
    let qnn_lib = data.join("qnn/lib");
    let ort_lib = env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).unwrap_or_else(|| "libonnxruntime.so".into());
    let backend = if backend { Backend::Htp(&qnn_lib) } else { Backend::Cpu(&ort_lib) };
    Supertonic::open(&model, backend).unwrap_or_else(|e| fail(&e.to_string()))
}

fn synth(tts: &mut Supertonic, input: &str, lang: &str, style: &Voice, steps: usize, speed: f32, seed: u64) -> Result<Vec<f32>, String> {
    let seed = if seed != 0 {
        seed
    } else {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
    };
    let mut samples = tts.synth(input, lang, style, steps, speed, seed).map_err(|e| e.to_string())?;
    wav::normalize(&mut samples, -19.0, 0.89);
    Ok(samples)
}

fn write(tts: &Supertonic, samples: &[f32], out: &str) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut w = std::io::BufWriter::new(file);
    wav::write(&mut w, samples, tts.rate()).and_then(|_| w.flush()).map_err(|e| format!("{out}: {e}"))
}

fn report(tts: &Supertonic, samples: &[f32], start: Instant) {
    let t = &tts.timing;
    eprintln!(
        "audio {:.2} s, total {:.2} s (load {:.2}, text {:.2}, flow {:.2})",
        samples.len() as f64 / tts.rate() as f64,
        start.elapsed().as_secs_f64(),
        t.load_s,
        t.cpu_s,
        t.flow_s
    );
}

struct Defaults {
    lang: String,
    voice: String,
    speed: f32,
    steps: usize,
    seed: u64,
    timing: bool,
}

enum Msg {
    Line(Vec<u8>),
    Eof,
    Signal(i32),
}

const SIGNALS: [i32; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

/// Blocks the stop signals in this thread and every thread started after it, so that only
/// [`serve_lines`]'s waiter takes them and the NPU is freed on the way out.
fn block_signals() -> libc::sigset_t {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in SIGNALS {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    }
}

/// The answers' stream: stdout as it was, while fd 1 itself goes to stderr because the QNN
/// libraries print their log lines there.
fn claim_stdout() -> std::fs::File {
    use std::os::fd::FromRawFd;
    unsafe {
        let fd = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        if fd < 0 || libc::dup2(2, 1) < 0 {
            fail(&format!("stdout: {}", std::io::Error::last_os_error()));
        }
        std::fs::File::from_raw_fd(fd)
    }
}

fn serve_lines(mut tts: Supertonic, signals: libc::sigset_t, answers: std::fs::File, d: Defaults) -> i32 {
    let stop = Arc::new(AtomicBool::new(false));
    tts.stop_on(stop.clone());
    let (tx, rx) = mpsc::channel();
    let sig_tx = tx.clone();
    let sig_stop = stop.clone();
    std::thread::spawn(move || {
        let mut sig = 0;
        while unsafe { libc::sigwait(&signals, &mut sig) } != 0 {}
        sig_stop.store(true, Ordering::Relaxed);
        let _ = sig_tx.send(Msg::Signal(sig));
    });
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        loop {
            let mut line = Vec::new();
            match stdin.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(Msg::Line(line)).is_err() {
                        return;
                    }
                }
            }
        }
        let _ = tx.send(Msg::Eof);
    });
    let start = Instant::now();
    if let Err(e) = tts.preload() {
        eprintln!("subline-tts: {e}");
        return 1;
    }
    if d.timing {
        eprintln!("subline-tts: ready in {:.2} s", start.elapsed().as_secs_f64());
    }
    let mut voices = std::collections::HashMap::new();
    let mut answers = std::io::LineWriter::new(answers);
    loop {
        let line = match rx.recv() {
            Ok(Msg::Line(l)) => l,
            Ok(Msg::Eof) | Err(_) => return 0,
            Ok(Msg::Signal(s)) => return 128 + s,
        };
        let answer = match std::str::from_utf8(&line) {
            Ok(line) if line.trim().is_empty() => Err("empty request".to_string()),
            Ok(line) => request(&mut tts, &mut voices, &d, line),
            Err(e) => Err(format!("bad request: {e}")),
        };
        if stop.load(Ordering::Relaxed) {
            if d.timing && answer.is_err() {
                eprintln!("subline-tts: stopped during a request");
            }
            return rx.iter().find_map(|m| if let Msg::Signal(s) = m { Some(128 + s) } else { None }).unwrap_or(1);
        }
        let answer = answer.unwrap_or_else(|e| json!({ "ok": false, "error": e }));
        if writeln!(answers, "{answer}").is_err() {
            return 0;
        }
    }
}

fn request(tts: &mut Supertonic, voices: &mut std::collections::HashMap<String, Voice>, d: &Defaults, line: &str) -> Result<Value, String> {
    let req: Value = serde_json::from_str(line).map_err(|e| format!("bad request: {e}"))?;
    let str_field = |k: &str| req.get(k).and_then(Value::as_str);
    let text = str_field("text").ok_or("bad request: no text")?;
    let out = str_field("out").ok_or("bad request: no out")?;
    if !Path::new(out).is_absolute() {
        return Err(format!("out must be an absolute path: {out}"));
    }
    let lang = match str_field("lang").filter(|l| !l.is_empty()).unwrap_or(&d.lang) {
        "auto" => text::guess_lang(text),
        l => l,
    };
    if !text::LANGS.contains(&lang) {
        return Err(format!("language {lang} is not supported"));
    }
    let voice = str_field("voice").filter(|v| !v.is_empty()).unwrap_or(&d.voice);
    let speed = match req.get("speed") {
        None | Some(Value::Null) => d.speed,
        Some(v) => v.as_f64().filter(|s| *s > 0.0 && s.is_finite()).ok_or("bad request: speed must be a positive number")? as f32,
    };
    if text.trim().is_empty() {
        return Err("empty text".into());
    }
    let start = Instant::now();
    if d.timing {
        eprintln!("subline-tts: {out}: started");
    }
    let before = tts.timing.clone();
    if !voices.contains_key(voice) {
        voices.insert(voice.to_owned(), tts.voice(voice).map_err(|e| e.to_string())?);
    }
    let samples = synth(tts, text, lang, &voices[voice], d.steps, speed, d.seed)?;
    write(tts, &samples, out)?;
    let secs = start.elapsed().as_secs_f64();
    let audio = samples.len() as f64 / tts.rate() as f64;
    if d.timing {
        let t = &tts.timing;
        eprintln!(
            "subline-tts: {out}: {secs:.3} s (text {:.3}, flow {:.3}) for {audio:.2} s ({lang} {voice} {speed})",
            t.cpu_s - before.cpu_s,
            t.flow_s - before.flow_s
        );
    }
    Ok(json!({ "ok": true, "out": out, "secs": round(secs), "audio": round(audio) }))
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn usage(msg: &str) -> ! {
    eprintln!("subline-tts: {msg}\nusage: subline-tts [--serve | --out FILE] [--lang LANG|auto] [--voice F1] [--speed 1.05] [--steps 8] [--seed N] [--backend auto|htp|cpu] [--timing]");
    exit(64)
}

fn fail(msg: &str) -> ! {
    eprintln!("subline-tts: {msg}");
    exit(1)
}
