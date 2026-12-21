//! Squeeze engine: probing, size estimation, ffmpeg argument building,
//! progress parsing and the export queue. Free of Tauri so it can be tested alone.

pub mod sizing;
pub mod probe;
pub mod progress;
pub mod naming;
pub mod ffargs;
pub mod estimate;
pub mod runner;
pub mod intake;
pub mod plan;
pub mod queue;
