//! Offline speech for subline: Supertonic 3 with its flow-matching steps and vocoder on the
//! Hexagon NPU (QNN HTP context binaries) and the small text models on the CPU (tract).

pub mod htp;
pub mod supertonic;
pub mod text;
pub mod wav;
