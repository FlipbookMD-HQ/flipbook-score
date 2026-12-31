//! The flipbook-score engine. It only turns data into data, so the same score always gives the
//! same notes and samples, in WebAssembly and natively.

mod compose;
mod effects;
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
pub use render::{Audio, AudioRange, Section, SAMPLE_RATE};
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

fn read(json: &[u8]) -> Result<Score, ScoreError> {
    let score: Score = serde_json::from_slice(json).map_err(|e| {
        ScoreError::score(
            format!("The score cannot be read: {e}."),
            "Check the score.",
        )
    })?;
    score.check()?;
    Ok(score)
}

/// Reads a score from JSON and makes its notes, sorted by time.
pub fn compose(json: &[u8]) -> Result<(Score, Vec<Note>), ScoreError> {
    let score = read(json)?;
    let notes = compose::notes(&score, &Tempo::new(&score.tempo))?;
    Ok((score, notes))
}

/// Reads a score without recordings from JSON, and makes its notes and sound.
pub fn render(json: &[u8]) -> Result<Track, ScoreError> {
    render_with(json, |_| Vec::new())
}

/// The same, also with recordings. `audio` gives what a part needs of its recording.
pub fn render_with(json: &[u8], audio: impl Fn(&str) -> Vec<f32>) -> Result<Track, ScoreError> {
    let (score, notes) = compose(json)?;
    let tempo = Tempo::new(&score.tempo);
    let instruments = render::instruments(&score)?;
    let mut mixer = render::Mixer::new(&score, &tempo, &notes, &instruments)?;
    for part in &score.parts {
        let audio = part.audio.as_ref().map(|_| audio(&part.id));
        mixer.step(&audio.unwrap_or_default())?;
    }
    let audio = mixer.finish();
    Ok(track(&score, &tempo, notes, audio))
}

/// Puts the sound together with everything else that belongs to a track.
fn track(score: &Score, tempo: &Tempo, mut notes: Vec<Note>, audio: Audio) -> Track {
    // A muted part is missing from the track. It was still played, to find its mistakes.
    let muted = |note: &Note| score.parts.iter().any(|p| p.mute && p.id == note.part);
    notes.retain(|note| !muted(note));
    let (beats, beat_times) = beats(score, tempo);
    Track {
        beat_times,
        midi: midi::write(score, tempo, &notes),
        notes,
        audio,
        beats,
    }
}

/// The beat where the track ends, and the seconds of every whole beat before it.
fn beats(score: &Score, tempo: &Tempo) -> (f64, Vec<f64>) {
    let end = tempo.beat(score.duration);
    let whole = (0..).map(f64::from).take_while(|beat| *beat < end - 1e-9);
    (end, whole.map(|beat| tempo.time(beat)).collect())
}

/// A score's notes and timing, without its sound.
pub struct Plan {
    pub notes: Vec<Note>,
    pub beats: f64,
    pub beat_times: Vec<f64>,
}

/// Makes the notes and finds what would stop the score from playing.
pub fn plan(json: &[u8]) -> Result<Plan, ScoreError> {
    let (score, notes) = compose(json)?;
    let tempo = Tempo::new(&score.tempo);
    render::check(&score, &tempo, &notes)?;
    let (beats, beat_times) = beats(&score, &tempo);
    Ok(Plan {
        notes,
        beats,
        beat_times,
    })
}

/// Plays a stretch of one part alone, in mono, before its volume and position. `range` is in frames.
pub fn render_section(
    json: &[u8],
    id: &str,
    range: std::ops::Range<usize>,
) -> Result<Section, ScoreError> {
    render_section_with(json, id, range, &[])
}

/// The same for a part with a recording. `audio` has the samples that `audio_range` names.
pub fn render_section_with(
    json: &[u8],
    id: &str,
    range: std::ops::Range<usize>,
    audio: &[f32],
) -> Result<Section, ScoreError> {
    let (score, notes) = compose(json)?;
    let tempo = Tempo::new(&score.tempo);
    render::render_section(&score, &tempo, &notes, id, range, audio)
}

/// The samples of its recording that a stretch of a part needs.
pub fn audio_range(
    json: &[u8],
    id: &str,
    range: std::ops::Range<usize>,
) -> Result<AudioRange, ScoreError> {
    let score = read(json)?;
    render::audio_range(&score, &Tempo::new(&score.tempo), id, range)
}

/// The latest frame from which the effects of a part can start and sound right at `start`.
pub fn effects_start(json: &[u8], id: &str, start: usize) -> Result<usize, ScoreError> {
    let score = read(json)?;
    render::effects_start(&score, &Tempo::new(&score.tempo), id, start)
}

/// Adds a part's effects to a stretch of its own sound, which was played without them and starts at
/// the frame `first`. Also returns what the next stretch needs as `memory`.
pub fn play_effects(
    json: &[u8],
    id: &str,
    first: usize,
    samples: &[f32],
    memory: &[u8],
) -> Result<(Section, Vec<u8>), ScoreError> {
    let score = read(json)?;
    let tempo = Tempo::new(&score.tempo);
    render::play_effects(&score, &tempo, id, first, samples, memory)
}

/// One note, to try a sound.
#[derive(serde::Deserialize)]
pub struct Trial {
    pub sound: String,
    pub pitch: i32,
    pub velocity: f64,
    /// Seconds until the key is released.
    pub duration: f64,
}

pub fn render_note(json: &[u8], trial: &Trial) -> Result<Vec<f32>, ScoreError> {
    let (score, _) = compose(json)?;
    let within = (0..=127).contains(&trial.pitch)
        && (0.0..=1.0).contains(&trial.velocity)
        && trial.duration > 0.0
        && trial.duration <= 10.0;
    if !within {
        return Err(ScoreError::score(
            "The note cannot be played.",
            "Use a pitch from 0 to 127, a velocity from 0 to 1 and up to 10 seconds.",
        ));
    }
    let note = Note {
        part: String::new(),
        time: 0.0,
        duration: trial.duration,
        pitch: trial.pitch,
        velocity: trial.velocity,
        index: 0,
        beat: 0.0,
        length: 0.0,
    };
    render::render_note(&score, &Tempo::new(&score.tempo), &trial.sound, &note)
}
