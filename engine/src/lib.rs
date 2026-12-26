//! The flipbook-score engine. It only turns data into data, so the same score always gives the
//! same notes and samples, in WebAssembly and natively.

mod compose;
#[cfg(target_arch = "wasm32")]
mod ffi;
mod melody;
mod random;
mod render;
mod rhythm;
mod score;

pub use render::{Audio, SAMPLE_RATE};
pub use score::{Note, Score};

#[derive(Debug, PartialEq)]
pub struct ScoreError(pub String);

pub struct Track {
    pub notes: Vec<Note>,
    pub audio: Audio,
}

/// Reads a score from JSON and makes its notes, sorted by time.
pub fn compose(json: &[u8]) -> Result<(Score, Vec<Note>), ScoreError> {
    let score: Score = serde_json::from_slice(json).map_err(|e| ScoreError(e.to_string()))?;
    score.check()?;
    let notes = compose::notes(&score)?;
    Ok((score, notes))
}

/// Reads a score from JSON and makes its notes and sound.
pub fn render(json: &[u8]) -> Result<Track, ScoreError> {
    let (score, notes) = compose(json)?;
    let audio = render::render(score.duration, &notes);
    Ok(Track { notes, audio })
}
