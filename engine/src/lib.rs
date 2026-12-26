//! The flipbook-score engine. It only turns data into data, so the same score always gives the
//! same notes and samples, in WebAssembly and natively.

mod compose;
mod error;
#[cfg(target_arch = "wasm32")]
mod ffi;
mod formula;
mod melody;
mod random;
mod render;
mod rhythm;
mod score;
mod sound;

pub use error::ScoreError;
pub use formula::Formula;
pub use render::{Audio, SAMPLE_RATE};
pub use score::{Note, Score};

pub struct Track {
    pub notes: Vec<Note>,
    pub audio: Audio,
}

/// Reads a score from JSON and makes its notes, sorted by time.
pub fn compose(json: &[u8]) -> Result<(Score, Vec<Note>), ScoreError> {
    let score: Score = serde_json::from_slice(json).map_err(|e| {
        ScoreError::score(
            format!("The score cannot be read: {e}."),
            "Check the score.",
        )
    })?;
    score.check()?;
    let notes = compose::notes(&score)?;
    Ok((score, notes))
}

/// Reads a score from JSON and makes its notes and sound.
pub fn render(json: &[u8]) -> Result<Track, ScoreError> {
    let (score, notes) = compose(json)?;
    let audio = render::render(&score, &notes)?;
    Ok(Track { notes, audio })
}
