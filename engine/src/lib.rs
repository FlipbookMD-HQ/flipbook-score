//! The flipbook-score engine. It only turns data into data, so the same score always gives the
//! same notes and samples, in WebAssembly and natively.

mod compose;
mod error;
#[cfg(target_arch = "wasm32")]
mod ffi;
mod formula;
mod melody;
mod midi;
mod random;
mod render;
mod rhythm;
mod score;
mod sound;
mod tempo;

pub use error::ScoreError;
pub use formula::Formula;
pub use render::{Audio, SAMPLE_RATE};
pub use score::{Note, Score};

use tempo::Tempo;

pub struct Track {
    pub notes: Vec<Note>,
    pub audio: Audio,
    /// The beat where the track ends.
    pub beats: f64,
    /// Seconds of every whole beat in the track.
    pub beat_times: Vec<f64>,
    pub midi: Vec<u8>,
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
    let notes = compose::notes(&score, &Tempo::new(&score.tempo))?;
    Ok((score, notes))
}

/// Reads a score from JSON and makes its notes and sound.
pub fn render(json: &[u8]) -> Result<Track, ScoreError> {
    let (score, notes) = compose(json)?;
    let tempo = Tempo::new(&score.tempo);
    let audio = render::render(&score, &tempo, &notes)?;
    let beats = tempo.beat(score.duration);
    let whole = (0..).map(f64::from).take_while(|beat| *beat < beats - 1e-9);
    Ok(Track {
        beat_times: whole.map(|beat| tempo.time(beat)).collect(),
        midi: midi::write(&score, &tempo, &notes),
        notes,
        audio,
        beats,
    })
}
