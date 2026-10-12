//! Supertonic 3: duration predictor and text encoder on the CPU (tract, exact text length),
//! vector estimator steps and vocoder on the HTP at a fixed text length and the smallest
//! latent-length bucket that fits.

use crate::{htp, text};
use serde_json::Value;
use std::{collections::HashMap, error::Error, fs, path::{Path, PathBuf}, time::Instant};
use tract_onnx::prelude::*;

pub const TEXT_LEN: usize = 256;
pub const BUCKETS: [usize; 3] = [64, 128, 256];
const LATENT_CH: usize = 144;

type Res<T> = Result<T, Box<dyn Error>>;

pub struct Voice {
    ttl: Vec<f32>,
    dp: Vec<f32>,
    dp_dims: Vec<usize>,
}

#[derive(Default, Debug, Clone)]
pub struct Timing {
    pub cpu_s: f64,
    pub npu_s: f64,
    pub load_s: f64,
}

pub struct Supertonic {
    dir: PathBuf,
    rate: u32,
    chunk: usize,
    indexer: Vec<i64>,
    dp: InferenceModel,
    te: InferenceModel,
    htp: htp::Htp,
    graphs: HashMap<(&'static str, usize), htp::Graph>,
    pub timing: Timing,
}

fn flatten(v: &Value, out: &mut Vec<f32>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| flatten(x, out)),
        Value::Number(n) => out.push(n.as_f64().unwrap_or(0.0) as f32),
        _ => {}
    }
}

fn json(p: &Path) -> Res<Value> {
    Ok(serde_json::from_slice(&fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)?)
}

/// Normal deviates from xorshift64* and Box-Muller.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f32 {
        ((-2.0 * self.next().ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()) as f32
    }
}

enum Chunk {
    Wav(Vec<f32>),
    TooLong,
}

impl Supertonic {
    /// `dir` holds `onnx/` (duration_predictor, text_encoder, tts.json, unicode_indexer.json),
    /// `voice_styles/` and `htp/` (`ve_L{n}.bin`, `voc_L{n}.bin` for each bucket).
    pub fn open(dir: &Path, qnn_lib: &Path) -> Res<Supertonic> {
        let t = Instant::now();
        let cfg = json(&dir.join("onnx/tts.json"))?;
        let rate = cfg["ae"]["sample_rate"].as_u64().ok_or("tts.json: ae.sample_rate")? as u32;
        let base = cfg["ae"]["base_chunk_size"].as_u64().ok_or("tts.json: ae.base_chunk_size")? as usize;
        let ccf = cfg["ttl"]["chunk_compress_factor"].as_u64().ok_or("tts.json: ttl.chunk_compress_factor")? as usize;
        let ldim = cfg["ttl"]["latent_dim"].as_u64().ok_or("tts.json: ttl.latent_dim")? as usize;
        if ldim * ccf != LATENT_CH {
            return Err(format!("latent channels {} differ from the NPU graphs' {LATENT_CH}", ldim * ccf).into());
        }
        let indexer = json(&dir.join("onnx/unicode_indexer.json"))?
            .as_array()
            .ok_or("unicode_indexer.json is not an array")?
            .iter()
            .map(|v| v.as_i64().unwrap_or(-1))
            .collect();
        let dp = tract_onnx::onnx().model_for_path(dir.join("onnx/duration_predictor.onnx"))?;
        let te = tract_onnx::onnx().model_for_path(dir.join("onnx/text_encoder.onnx"))?;
        let htp = htp::Htp::open(qnn_lib)?;
        let timing = Timing { load_s: t.elapsed().as_secs_f64(), ..Default::default() };
        Ok(Supertonic { dir: dir.to_owned(), rate, chunk: base * ccf, indexer, dp, te, htp, graphs: HashMap::new(), timing })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn voice(&self, name: &str) -> Res<Voice> {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("no such voice: {name:?}").into());
        }
        let v = json(&self.dir.join("voice_styles").join(format!("{name}.json")))?;
        let (mut ttl, mut dp) = (Vec::new(), Vec::new());
        flatten(&v["style_ttl"]["data"], &mut ttl);
        flatten(&v["style_dp"]["data"], &mut dp);
        let dp_dims = v["style_dp"]["dims"].as_array().ok_or("style_dp.dims")?.iter().map(|d| d.as_u64().unwrap_or(0) as usize).collect();
        if ttl.len() != 50 * 256 {
            return Err(format!("voice {name}: style_ttl has {} values", ttl.len()).into());
        }
        Ok(Voice { ttl, dp, dp_dims })
    }

    fn graph(&mut self, kind: &'static str, bucket: usize) -> Res<&mut htp::Graph> {
        if !self.graphs.contains_key(&(kind, bucket)) {
            let t = Instant::now();
            let g = self.htp.load(&self.dir.join("htp").join(format!("{kind}_L{bucket}.bin")))?;
            self.timing.load_s += t.elapsed().as_secs_f64();
            self.graphs.insert((kind, bucket), g);
        }
        Ok(self.graphs.get_mut(&(kind, bucket)).unwrap())
    }

    fn cpu(model: &InferenceModel, ids: &[i64], style: (&[f32], &[usize]), mask: &[f32]) -> Res<Tensor> {
        let t = ids.len();
        let plan = model
            .clone()
            .with_input_fact(0, i64::fact([1, t]).into())?
            .with_input_fact(1, f32::fact(style.1).into())?
            .with_input_fact(2, f32::fact([1, 1, t]).into())?
            .into_optimized()?
            .into_runnable()?;
        let out = plan.run(tvec!(
            Tensor::from_shape(&[1, t], ids)?.into(),
            Tensor::from_shape(style.1, style.0)?.into(),
            Tensor::from_shape(&[1, 1, t], mask)?.into()
        ))?;
        Ok(out[0].clone().into_tensor())
    }

    fn infer(&mut self, chunk: &str, lang: &str, voice: &Voice, steps: usize, speed: f32, rng: &mut Rng) -> Res<Chunk> {
        let s = text::preprocess(chunk, lang);
        let ids: Vec<i64> = s
            .chars()
            .filter_map(|c| self.indexer.get(c as usize).copied().filter(|&i| i >= 0))
            .collect();
        let t = ids.len();
        if t > TEXT_LEN {
            return Ok(Chunk::TooLong);
        }
        let cpu = Instant::now();
        let mask = vec![1.0f32; t];
        let dur = Self::cpu(&self.dp, &ids, (&voice.dp, &voice.dp_dims), &mask)?;
        let dur = dur.to_plain_array_view::<f32>()?.iter().next().copied().ok_or("no duration")? / speed;
        let wav_len = (dur * self.rate as f32) as usize;
        let l = wav_len.div_ceil(self.chunk);
        let Some(&bucket) = BUCKETS.iter().find(|&&b| b >= l) else {
            return Ok(Chunk::TooLong);
        };
        let emb = Self::cpu(&self.te, &ids, (&voice.ttl, &[1, 50, 256]), &mask)?;
        let emb: Vec<f32> = emb.to_plain_array_view::<f32>()?.iter().copied().collect();
        self.timing.cpu_s += cpu.elapsed().as_secs_f64();

        let mut text_emb = vec![0.0f32; 256 * TEXT_LEN];
        for c in 0..256 {
            text_emb[c * TEXT_LEN..c * TEXT_LEN + t].copy_from_slice(&emb[c * t..(c + 1) * t]);
        }
        let mut text_mask = vec![0.0f32; TEXT_LEN];
        text_mask[..t].fill(1.0);
        let mut latent_mask = vec![0.0f32; bucket];
        latent_mask[..l].fill(1.0);
        let mut x = vec![0.0f32; LATENT_CH * bucket];
        for c in 0..LATENT_CH {
            for i in 0..l {
                x[c * bucket + i] = rng.normal();
            }
        }
        let total = [steps as f32];
        let npu = Instant::now();
        let ttl = voice.ttl.clone();
        let ve = self.graph("ve", bucket)?;
        for step in 0..steps {
            let cur = [step as f32];
            let out = ve.run(&[
                ("noisy_latent", &x),
                ("text_emb", &text_emb),
                ("style_ttl", &ttl),
                ("latent_mask", &latent_mask),
                ("text_mask", &text_mask),
                ("current_step", &cur),
                ("total_step", &total),
            ])?;
            x = out.into_iter().next().ok_or("vector estimator gave no output")?.1;
        }
        let voc = self.graph("voc", bucket)?;
        let mut wav = voc.run(&[("latent", &x)])?.into_iter().next().ok_or("vocoder gave no output")?.1;
        self.timing.npu_s += npu.elapsed().as_secs_f64();
        wav.truncate(wav_len);
        Ok(Chunk::Wav(wav))
    }

    pub fn synth(&mut self, input: &str, lang: &str, voice: &Voice, steps: usize, speed: f32, seed: u64) -> Res<Vec<f32>> {
        let mut rng = Rng(seed | 1);
        let max_len = if matches!(lang, "ko" | "ja") { 100 } else { 300 };
        let mut queue: std::collections::VecDeque<String> = text::chunks(input, max_len).into();
        let mut out = Vec::new();
        while let Some(c) = queue.pop_front() {
            match self.infer(&c, lang, voice, steps, speed, &mut rng)? {
                Chunk::Wav(w) => {
                    if !out.is_empty() {
                        out.extend(std::iter::repeat_n(0.0, (0.3 * self.rate as f32) as usize));
                    }
                    out.extend(w);
                }
                Chunk::TooLong if c.chars().count() > 1 => {
                    let (a, b) = text::halve(&c);
                    queue.push_front(b);
                    queue.push_front(a);
                }
                Chunk::TooLong => return Err(format!("cannot fit {c:?} in the NPU graphs").into()),
            }
        }
        Ok(out)
    }
}
