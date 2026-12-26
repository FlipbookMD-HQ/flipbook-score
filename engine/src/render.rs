use crate::random::Random;
use crate::score::{Note, Part, Score};
use crate::sound::{Instrument, Voice};
use crate::tempo::Tempo;
use crate::ScoreError;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_4, SQRT_2};

pub const SAMPLE_RATE: usize = 48_000;
/// Samples worked on together, small enough to stay in the processor's fastest memory.
pub const BLOCK: usize = 64;
const LEVEL: f64 = 0.2;
const LOUDEST: f64 = 0.98;
/// Seconds that a note cut off by the end of the track takes to fade.
const LAST_FADE: f64 = 0.3;
/// Quieter notes can be cut off without anybody hearing it: 40 dB below full level.
const AUDIBLE: f64 = 0.01;
/// Sine waves times seconds. This takes about 20 seconds to play.
const MAX_WORK: f64 = 120_000.0;

#[derive(Debug)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// How much a mix that was too loud was turned down, or 1.
    pub gain: f64,
    /// The parts with notes that had to be faded out because the track ended.
    pub trimmed: Vec<String>,
}

/// Plays the notes into stereo audio of exactly the score's length.
pub fn render(score: &Score, tempo: &Tempo, notes: &[Note]) -> Result<Audio, ScoreError> {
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
        parts.insert(part.id.as_str(), Channel::new(part, instrument));
    }

    let frames = (score.duration * rate).round() as usize;
    let start = |note: &Note| ((note.time * rate).round() as usize).min(frames);
    let work: f64 = notes
        .iter()
        .map(|note| {
            let instrument = parts[note.part.as_str()].instrument;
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

    let mut left = vec![0.0f64; frames];
    let mut right = vec![0.0f64; frames];
    let mut sound = Vec::new();
    for note in notes {
        let channel = parts.get_mut(note.part.as_str()).unwrap();
        let instrument = channel.instrument;
        let from = start(note);
        let wanted = from + instrument.frames(note.duration);
        let end = wanted.min(frames);
        let voice = Voice {
            freq: 440.0 * libm::pow(2.0, f64::from(note.pitch - 69) / 12.0),
            velocity: note.velocity,
            gate: note.duration,
            time: note.time,
            tempo,
        };
        let mut random = Random::new(
            score.seed,
            &format!("{}/noise/{}", note.part, channel.played),
        );
        channel.played += 1;
        sound.clear();
        sound.resize(end - from, 0.0);
        instrument.play(&voice, note.velocity * LEVEL, &mut random, &mut sound)?;
        if wanted > end {
            let level = instrument.level((end - from) as f64 / rate, note.duration);
            channel.trimmed |= level > AUDIBLE && channel.left + channel.right > 0.0;
            fade_out(&mut sound);
        }
        let out = left[from..end].iter_mut().zip(&mut right[from..end]);
        for ((l, r), value) in out.zip(&sound) {
            *l += value * channel.left;
            *r += value * channel.right;
        }
    }

    let samples = left.iter().chain(&right);
    let peak = samples.fold(0.0f64, |max, v| max.max(v.abs()));
    // Turn a mix that is too loud down as a whole, so its sound does not change.
    let gain = if peak > LOUDEST { LOUDEST / peak } else { 1.0 };
    let finish = |side: Vec<f64>| side.into_iter().map(|v| (v * gain) as f32).collect();
    let trimmed = score.parts.iter().map(|part| &part.id);
    let trimmed = trimmed.filter(|id| parts[id.as_str()].trimmed).cloned();
    Ok(Audio {
        trimmed: trimmed.collect(),
        left: finish(left),
        right: finish(right),
        gain,
    })
}

/// One part's place in the mix.
struct Channel<'a> {
    instrument: &'a Instrument,
    left: f64,
    right: f64,
    /// Notes so far, so each one gets its own noise.
    played: usize,
    trimmed: bool,
}

impl<'a> Channel<'a> {
    /// Equal-power panning: a part keeps its loudness wherever it is, and the middle changes nothing.
    fn new(part: &Part, instrument: &'a Instrument) -> Self {
        let angle = (part.pan + 1.0) * FRAC_PI_4;
        Self {
            instrument,
            left: part.gain * SQRT_2 * libm::cos(angle).max(0.0),
            right: part.gain * SQRT_2 * libm::sin(angle).max(0.0),
            played: 0,
            trimmed: false,
        }
    }
}

/// Ends a sound at zero. A very short one uses half its length, so its start stays clear.
fn fade_out(sound: &mut [f64]) {
    let length = ((LAST_FADE * SAMPLE_RATE as f64) as usize).min(sound.len() / 2);
    for (i, value) in sound.iter_mut().rev().take(length).enumerate() {
        let x = i as f64 / length as f64;
        *value *= x * x * (3.0 - 2.0 * x);
    }
}
