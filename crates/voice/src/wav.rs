use std::io::{self, Write};

/// Mono 16-bit PCM.
pub fn write(mut w: impl Write, samples: &[f32], rate: u32) -> io::Result<()> {
    let data = (samples.len() * 2) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&(rate * 2).to_le_bytes())?;
    w.write_all(&2u16.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data.to_le_bytes())?;
    let mut buf = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        buf.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w.write_all(&buf)
}

/// Scales speech to about `target_db` dBFS RMS over the voiced samples, peak at most `peak`.
pub fn normalize(x: &mut [f32], target_db: f32, peak: f32) {
    let voiced: Vec<f64> = x.iter().filter(|s| s.abs() > 1e-4).map(|&s| s as f64).collect();
    if voiced.is_empty() {
        return;
    }
    let rms = (voiced.iter().map(|s| s * s).sum::<f64>() / voiced.len() as f64).sqrt() as f32;
    let max = x.iter().fold(0f32, |m, s| m.max(s.abs()));
    let gain = (10f32.powf(target_db / 20.0) / rms).min(peak / max);
    x.iter_mut().for_each(|s| *s *= gain);
}
