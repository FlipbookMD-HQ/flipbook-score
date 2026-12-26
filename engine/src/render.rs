use crate::random::Random;
use crate::score::{Note, Score};
use crate::sound::{Instrument, Voice};
use crate::ScoreError;
use std::collections::BTreeMap;

pub const SAMPLE_RATE: usize = 48_000;
/// Samples worked on together, small enough to stay in the processor's fastest memory.
pub const BLOCK: usize = 64;
const LEVEL: f64 = 0.2;
const LOUDEST: f64 = 0.98;
/// Seconds at the end of the track, so notes that still sound do not click.
const LAST_FADE: f64 = 0.01;
/// Sine waves times seconds. This takes about 20 seconds to play.
const MAX_WORK: f64 = 120_000.0;

#[derive(Debug)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// How much a mix that was too loud was turned down, or 1.
    pub gain: f64,
}

/// Plays the notes into stereo audio of exactly the score's length.
pub fn render(score: &Score, notes: &[Note]) -> Result<Audio, ScoreError> {
    let rate = SAMPLE_RATE as f64;
    let mut instruments = BTreeMap::new();
    for (name, sound) in &score.sounds {
        instruments.insert(name.as_str(), Instrument::new(name, sound)?);
    }
    let mut parts = BTreeMap::new();
    for part in &score.parts {
        let Some(instrument) = instruments.get(part.sound.as_str()) else {
            let message = format!("The part {:?} uses a sound that does not exist.", part.id);
            return Err(ScoreError::score(message, "Add it to sounds."));
        };
        parts.insert(part.id.as_str(), (instrument, 0usize));
    }

    let frames = (score.duration * rate).round() as usize;
    let start = |note: &Note| ((note.time * rate).round() as usize).min(frames);
    let work: f64 = notes
        .iter()
        .map(|note| {
            let (instrument, _) = parts[note.part.as_str()];
            let length = instrument.frames(note.duration).min(frames - start(note));
            (length * instrument.waves()) as f64 / rate
        })
        .sum();
    if work > MAX_WORK {
        return Err(ScoreError::score(
            "The score is too heavy to play.",
            "Use shorter releases, fewer partials or fewer notes.",
        ));
    }

    let mut mix = vec![0.0f64; frames];
    for note in notes {
        let (instrument, played) = parts.get_mut(note.part.as_str()).unwrap();
        let from = start(note);
        let end = (from + instrument.frames(note.duration)).min(frames);
        let voice = Voice {
            freq: 440.0 * libm::pow(2.0, f64::from(note.pitch - 69) / 12.0),
            velocity: note.velocity,
            gate: note.duration,
            beat: note.time * score.bpm / 60.0,
            beats_per_second: score.bpm / 60.0,
        };
        let mut random = Random::new(score.seed, &format!("{}/noise/{played}", note.part));
        *played += 1;
        let gain = note.velocity * LEVEL;
        instrument.play(&voice, gain, &mut random, &mut mix[from..end])?;
    }
    let fade = LAST_FADE * rate;
    for (i, value) in mix.iter_mut().rev().take(fade as usize).enumerate() {
        *value *= i as f64 / fade;
    }

    let peak = mix.iter().fold(0.0f64, |max, v| max.max(v.abs()));
    // Turn a mix that is too loud down as a whole, so its sound does not change.
    let gain = if peak > LOUDEST { LOUDEST / peak } else { 1.0 };
    let left: Vec<f32> = mix.into_iter().map(|v| (v * gain) as f32).collect();
    // Every part is in the middle until US-53 adds stereo positions.
    let right = left.clone();
    Ok(Audio { left, right, gain })
}
