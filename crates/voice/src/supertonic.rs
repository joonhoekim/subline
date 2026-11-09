//! Supertonic 3 on the HTP or on the CPU.
//! HTP: duration predictor and text encoder on the CPU (tract, exact text length), vector
//! estimator steps and vocoder on the HTP at a fixed text length and the smallest latent-length
//! bucket that fits. CPU: all four in ONNX Runtime at exact lengths.

use crate::{htp, text};
use serde_json::Value;
use ort::{session::Session, value::TensorRef};
use std::{
    collections::HashMap,
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tract_onnx::prelude::*;

pub const TEXT_LEN: usize = 256;
pub const BUCKETS: [usize; 3] = [64, 128, 256];
const LATENT_CH: usize = 144;
const CPU_THREADS: usize = 4;

type Res<T> = Result<T, Box<dyn Error>>;

pub struct Voice {
    ttl: Vec<f32>,
    dp: Vec<f32>,
    dp_dims: Vec<usize>,
}

#[derive(Default, Debug, Clone)]
pub struct Timing {
    pub cpu_s: f64,
    pub flow_s: f64,
    pub load_s: f64,
}

pub struct Supertonic {
    dir: PathBuf,
    rate: u32,
    chunk: usize,
    indexer: Vec<i64>,
    engine: Engine,
    stop: Option<Arc<AtomicBool>>,
    pub timing: Timing,
}

enum Engine {
    Htp { dp: TextModel, te: TextModel, htp: htp::Htp, graphs: HashMap<(&'static str, usize), htp::Graph> },
    Cpu { dp: Session, te: Session, ve: Session, voc: Session },
}

pub enum Backend<'a> {
    /// The QNN libraries' directory.
    Htp(&'a Path),
    /// `libonnxruntime.so`, a path or a name for the dynamic loader.
    Cpu(&'a Path),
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

fn stopped(flag: &Option<Arc<AtomicBool>>) -> Res<()> {
    match flag {
        Some(f) if f.load(Ordering::Relaxed) => Err("stopped".into()),
        _ => Ok(()),
    }
}

/// A text model (ids, style, mask) for tract with optimized plans kept for the last
/// [`PLANS`] text lengths (a repeated line, an announcement). Optimizing costs 0.2–0.6 s and a
/// plan holds about 15 MB; the models do not analyse with a symbolic length, and padding the
/// text changes the result.
struct TextModel {
    model: InferenceModel,
    plans: Vec<((usize, Vec<usize>), Arc<TypedRunnableModel>)>,
}

const PLANS: usize = 4;

impl TextModel {
    fn new(model: InferenceModel) -> Self {
        TextModel { model, plans: Vec::new() }
    }

    fn plan(&mut self, t: usize, style: &[usize]) -> Res<Arc<TypedRunnableModel>> {
        let key = (t, style.to_vec());
        if let Some(i) = self.plans.iter().position(|(k, _)| *k == key) {
            let hit = self.plans.remove(i);
            self.plans.push(hit);
        } else {
            let plan = self
                .model
                .clone()
                .with_input_fact(0, i64::fact([1, t]).into())?
                .with_input_fact(1, f32::fact(style).into())?
                .with_input_fact(2, f32::fact([1, 1, t]).into())?
                .into_optimized()?
                .into_runnable()?;
            if self.plans.len() == PLANS {
                self.plans.remove(0);
            }
            self.plans.push((key, plan));
        }
        Ok(self.plans.last().unwrap().1.clone())
    }

    fn run(&mut self, ids: &[i64], style: (&[f32], &[usize]), mask: &[f32]) -> Res<Vec<f32>> {
        let t = ids.len();
        let out = self.plan(t, style.1)?.run(tvec!(
            Tensor::from_shape(&[1, t], ids)?.into(),
            Tensor::from_shape(style.1, style.0)?.into(),
            Tensor::from_shape(&[1, 1, t], mask)?.into()
        ))?;
        Ok(out[0].to_plain_array_view::<f32>()?.iter().copied().collect())
    }
}

enum Chunk {
    Wav(Vec<f32>),
    TooLong,
}

impl Supertonic {
    /// `dir` holds `onnx/` (duration_predictor, text_encoder, tts.json, unicode_indexer.json),
    /// `voice_styles/`, and for the HTP `htp/` (`ve_L{n}.bin`, `voc_L{n}.bin` for each bucket) or
    /// for the CPU `onnx/vector_estimator.onnx` and `onnx/vocoder.onnx`.
    pub fn open(dir: &Path, backend: Backend) -> Res<Supertonic> {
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
        let engine = match backend {
            Backend::Htp(qnn_lib) => Engine::Htp {
                dp: TextModel::new(tract_onnx::onnx().model_for_path(dir.join("onnx/duration_predictor.onnx"))?),
                te: TextModel::new(tract_onnx::onnx().model_for_path(dir.join("onnx/text_encoder.onnx"))?),
                htp: htp::Htp::open(qnn_lib)?,
                graphs: HashMap::new(),
            },
            Backend::Cpu(ort_lib) => {
                ort::init_from(ort_lib).map_err(|e| format!("{}: {e}", ort_lib.display()))?.commit();
                let session = |name: &str| -> Res<Session> {
                    let path = dir.join("onnx").join(name);
                    let mut b = Session::builder()?.with_intra_threads(CPU_THREADS).map_err(|e| e.to_string())?;
                    Ok(b.commit_from_file(&path).map_err(|e| format!("{}: {e}", path.display()))?)
                };
                Engine::Cpu {
                    dp: session("duration_predictor.onnx")?,
                    te: session("text_encoder.onnx")?,
                    ve: session("vector_estimator.onnx")?,
                    voc: session("vocoder.onnx")?,
                }
            }
        };
        let timing = Timing { load_s: t.elapsed().as_secs_f64(), ..Default::default() };
        Ok(Supertonic { dir: dir.to_owned(), rate, chunk: base * ccf, indexer, engine, stop: None, timing })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Once `flag` is set, [`Supertonic::synth`] gives up between steps with an error.
    pub fn stop_on(&mut self, flag: Arc<AtomicBool>) {
        self.stop = Some(flag);
    }

    /// Loads every HTP context now instead of on first use; nothing to do on the CPU.
    pub fn preload(&mut self) -> Res<()> {
        if let Engine::Htp { htp, graphs, .. } = &mut self.engine {
            for kind in ["ve", "voc"] {
                for b in BUCKETS {
                    Self::graph(htp, graphs, &self.dir, &mut self.timing, kind, b)?;
                }
            }
        }
        Ok(())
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

    fn graph<'a>(
        htp: &htp::Htp,
        graphs: &'a mut HashMap<(&'static str, usize), htp::Graph>,
        dir: &Path,
        timing: &mut Timing,
        kind: &'static str,
        bucket: usize,
    ) -> Res<&'a mut htp::Graph> {
        if !graphs.contains_key(&(kind, bucket)) {
            let t = Instant::now();
            let g = htp.load(&dir.join("htp").join(format!("{kind}_L{bucket}.bin")))?;
            timing.load_s += t.elapsed().as_secs_f64();
            graphs.insert((kind, bucket), g);
        }
        Ok(graphs.get_mut(&(kind, bucket)).unwrap())
    }

    /// Inputs in the model's order, as (shape, data).
    fn run_ort(session: &mut Session, inputs: &[(&[usize], &[f32])]) -> Res<Vec<f32>> {
        let values = inputs
            .iter()
            .map(|&(shape, data)| Ok(TensorRef::from_array_view((shape.to_vec(), data))?.into()))
            .collect::<Res<Vec<ort::session::SessionInputValue>>>()?;
        let out = session.run(values.as_slice())?;
        Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
    }

    fn text_ort(session: &mut Session, ids: &[i64], style: (&[f32], &[usize]), mask: &[f32]) -> Res<Vec<f32>> {
        let t = ids.len();
        let out = session.run(ort::inputs![
            TensorRef::from_array_view((vec![1, t], ids))?,
            TensorRef::from_array_view((style.1.to_vec(), style.0))?,
            TensorRef::from_array_view((vec![1, 1, t], mask))?
        ])?;
        Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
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
        let dp_style = (&voice.dp[..], &voice.dp_dims[..]);
        let dur = match &mut self.engine {
            Engine::Htp { dp, .. } => dp.run(&ids, dp_style, &mask)?,
            Engine::Cpu { dp, .. } => Self::text_ort(dp, &ids, dp_style, &mask)?,
        };
        let dur = dur.first().copied().ok_or("no duration")? / speed;
        let wav_len = (dur * self.rate as f32) as usize;
        let l = wav_len.div_ceil(self.chunk);
        let (tw, bucket) = match self.engine {
            Engine::Htp { .. } => match BUCKETS.iter().find(|&&b| b >= l) {
                Some(&b) => (TEXT_LEN, b),
                None => return Ok(Chunk::TooLong),
            },
            Engine::Cpu { .. } => (t, l),
        };
        let ttl_style = (&voice.ttl[..], &[1usize, 50, 256][..]);
        let emb = match &mut self.engine {
            Engine::Htp { te, .. } => te.run(&ids, ttl_style, &mask)?,
            Engine::Cpu { te, .. } => Self::text_ort(te, &ids, ttl_style, &mask)?,
        };
        self.timing.cpu_s += cpu.elapsed().as_secs_f64();

        let mut text_emb = vec![0.0f32; 256 * tw];
        for c in 0..256 {
            text_emb[c * tw..c * tw + t].copy_from_slice(&emb[c * t..(c + 1) * t]);
        }
        let mut text_mask = vec![0.0f32; tw];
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
        let flow = Instant::now();
        let ttl = &voice.ttl;
        let stop = &self.stop;
        let mut wav = match &mut self.engine {
            Engine::Htp { htp, graphs, .. } => {
                let ve = Self::graph(htp, graphs, &self.dir, &mut self.timing, "ve", bucket)?;
                for step in 0..steps {
                    stopped(stop)?;
                    let cur = [step as f32];
                    let out = ve.run(&[
                        ("noisy_latent", &x),
                        ("text_emb", &text_emb),
                        ("style_ttl", ttl),
                        ("latent_mask", &latent_mask),
                        ("text_mask", &text_mask),
                        ("current_step", &cur),
                        ("total_step", &total),
                    ])?;
                    x = out.into_iter().next().ok_or("vector estimator gave no output")?.1;
                }
                let voc = Self::graph(htp, graphs, &self.dir, &mut self.timing, "voc", bucket)?;
                voc.run(&[("latent", &x)])?.into_iter().next().ok_or("vocoder gave no output")?.1
            }
            Engine::Cpu { ve, voc, .. } => {
                for step in 0..steps {
                    stopped(stop)?;
                    let cur = [step as f32];
                    x = Self::run_ort(
                        ve,
                        &[
                            (&[1, LATENT_CH, bucket], &x),
                            (&[1, 256, tw], &text_emb),
                            (&[1, 50, 256], ttl),
                            (&[1, 1, bucket], &latent_mask),
                            (&[1, 1, tw], &text_mask),
                            (&[1], &cur),
                            (&[1], &total),
                        ],
                    )?;
                }
                Self::run_ort(voc, &[(&[1, LATENT_CH, bucket], &x)])?
            }
        };
        self.timing.flow_s += flow.elapsed().as_secs_f64();
        wav.truncate(wav_len);
        Ok(Chunk::Wav(wav))
    }

    pub fn synth(&mut self, input: &str, lang: &str, voice: &Voice, steps: usize, speed: f32, seed: u64) -> Res<Vec<f32>> {
        let mut rng = Rng(seed | 1);
        let max_len = if matches!(lang, "ko" | "ja") { 100 } else { 300 };
        let mut queue: std::collections::VecDeque<String> = text::chunks(input, max_len).into();
        let mut out = Vec::new();
        while let Some(c) = queue.pop_front() {
            stopped(&self.stop)?;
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
