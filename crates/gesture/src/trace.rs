use std::{
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

/// Coordinates are normalized to 0..1 in the touch device's native orientation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum TouchEvent {
    Down { slot: u32, x: f64, y: f64 },
    Motion { slot: u32, x: f64, y: f64 },
    Up { slot: u32 },
    Frame,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Timed {
    pub t_us: u64,
    #[serde(flatten)]
    pub event: TouchEvent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceHeader {
    pub subline_trace: u32,
    pub device: String,
    pub size_mm: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub header: TraceHeader,
    pub events: Vec<Timed>,
}

impl TraceHeader {
    pub const VERSION: u32 = 1;
}

impl Trace {
    pub fn read(path: impl AsRef<Path>) -> io::Result<Self> {
        let mut lines = BufReader::new(File::open(path)?).lines();
        let header: TraceHeader =
            serde_json::from_str(&lines.next().ok_or(io::ErrorKind::UnexpectedEof)??)?;
        if header.subline_trace != TraceHeader::VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("trace version {}", header.subline_trace),
            ));
        }
        let events = lines
            .filter(|l| !l.as_ref().is_ok_and(|l| l.trim().is_empty()))
            .map(|l| Ok(serde_json::from_str(&l?)?))
            .collect::<io::Result<_>>()?;
        Ok(Self { header, events })
    }

    pub fn write(&self, path: impl AsRef<Path>) -> io::Result<()> {
        let mut out = BufWriter::new(File::create(path)?);
        writeln!(out, "{}", serde_json::to_string(&self.header)?)?;
        for event in &self.events {
            writeln!(out, "{}", serde_json::to_string(event)?)?;
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_format() {
        let down = Timed {
            t_us: 5,
            event: TouchEvent::Down {
                slot: 1,
                x: 0.25,
                y: 0.5,
            },
        };
        assert_eq!(
            serde_json::to_string(&down).unwrap(),
            r#"{"t_us":5,"type":"down","slot":1,"x":0.25,"y":0.5}"#
        );
        let frame = Timed {
            t_us: 6,
            event: TouchEvent::Frame,
        };
        assert_eq!(
            serde_json::to_string(&frame).unwrap(),
            r#"{"t_us":6,"type":"frame"}"#
        );
    }

    #[test]
    fn round_trip() {
        let trace = Trace {
            header: TraceHeader {
                subline_trace: 1,
                device: "test".into(),
                size_mm: Some((118.0, 189.0)),
                note: None,
            },
            events: vec![
                Timed {
                    t_us: 0,
                    event: TouchEvent::Down {
                        slot: 0,
                        x: 0.1,
                        y: 0.2,
                    },
                },
                Timed {
                    t_us: 0,
                    event: TouchEvent::Frame,
                },
                Timed {
                    t_us: 8000,
                    event: TouchEvent::Up { slot: 0 },
                },
                Timed {
                    t_us: 8000,
                    event: TouchEvent::Frame,
                },
            ],
        };
        let path = std::env::temp_dir().join(format!("subline-trace-{}.jsonl", std::process::id()));
        trace.write(&path).unwrap();
        assert_eq!(Trace::read(&path).unwrap(), trace);
        std::fs::remove_file(path).unwrap();
    }
}
