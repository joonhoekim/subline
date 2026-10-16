//! subline-tts: text on stdin, WAV out, Supertonic 3 on the NPU or the CPU.
//!
//! Usage: subline-tts [--out FILE] [--lang LANG|auto] [--voice F1] [--speed 1.05] [--steps 8] [--seed N] [--backend auto|htp|cpu] [--timing]
//! Defaults follow nautice's TTS command contract: `NAUTICE_TTS_OUT`, `NAUTICE_TTS_LANG`, `NAUTICE_TTS_RATE`,
//! `NAUTICE_TTS_VOICE` (F1–F5, M1–M5).
//! Data comes from `SUBLINE_VOICE_DIR` (default `~/.local/share/subline/voice`). Exit status 2 means
//! the language is not supported, so a caller can fall back to another engine. `auto` takes the
//! NPU when there are HTP contexts (`supertonic-3/htp`) and the build has QNN, else the CPU, which
//! opens ONNX Runtime from `ORT_DYLIB_PATH` (default `libonnxruntime.so`).

use std::{env, io::Read, path::PathBuf, process::exit, time::Instant};
use subline_voice::{
    htp,
    supertonic::{Backend, Supertonic},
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
            _ => usage(&format!("unknown argument {a}")),
        }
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
    if seed == 0 {
        seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    }

    let data = env::var_os("SUBLINE_VOICE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share/subline/voice"));
    // SAFETY: single-threaded here, before any library that reads the environment is loaded.
    unsafe { htp::set_dsp_path(&data.join("qnn/dsp")) };
    let start = Instant::now();
    let model = data.join("supertonic-3");
    let backend = match backend.as_str() {
        "htp" => true,
        "cpu" => false,
        "auto" => htp::AVAILABLE && model.join("htp").is_dir(),
        _ => usage("bad --backend"),
    };
    let qnn_lib = data.join("qnn/lib");
    let ort_lib = env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).unwrap_or_else(|| "libonnxruntime.so".into());
    let backend = if backend { Backend::Htp(&qnn_lib) } else { Backend::Cpu(&ort_lib) };
    let mut tts = Supertonic::open(&model, backend).unwrap_or_else(|e| fail(&e.to_string()));
    let style = tts.voice(&voice).unwrap_or_else(|e| fail(&e.to_string()));
    let mut samples = tts.synth(&input, &lang, &style, steps, speed, seed).unwrap_or_else(|e| fail(&e.to_string()));
    wav::normalize(&mut samples, -19.0, 0.89);
    let file = std::fs::File::create(&out).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    wav::write(std::io::BufWriter::new(file), &samples, tts.rate()).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
    if timing {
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
}

fn usage(msg: &str) -> ! {
    eprintln!("subline-tts: {msg}\nusage: subline-tts [--out FILE] [--lang LANG|auto] [--voice F1] [--speed 1.05] [--steps 8] [--seed N] [--backend auto|htp|cpu] [--timing]");
    exit(64)
}

fn fail(msg: &str) -> ! {
    eprintln!("subline-tts: {msg}");
    exit(1)
}
