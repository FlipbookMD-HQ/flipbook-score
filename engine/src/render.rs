use crate::random::Random;
use crate::score::{Note, Part, Score};
use crate::sound::{Instrument, Voice};
use crate::tempo::Tempo;
use crate::ScoreError;
use serde::Serialize;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_4, SQRT_2};

pub const SAMPLE_RATE: usize = 48_000;
/// Samples worked on together, small enough to stay in the processor's fastest memory.
pub const BLOCK: usize = 64;
/// Energy values per second.
pub const ENERGY_RATE: usize = 60;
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
    pub energy: Energy,
}

/// How strong the sound is over time, from 0 to 1. The mix and each part have their own loudest
/// moment at 1, so a quiet part can drive an animation too.
#[derive(Debug, Serialize)]
pub struct Energy {
    pub rate: usize,
    pub mix: Vec<f64>,
    pub parts: BTreeMap<String, Vec<f64>>,
}

/// Plays the notes into stereo audio of exactly the score's length.
pub fn render(score: &Score, tempo: &Tempo, notes: &[Note]) -> Result<Audio, ScoreError> {
    let rate = SAMPLE_RATE as f64;
    let mut instruments = BTreeMap::new();
    for (name, sound) in &score.sounds {
        instruments.insert(name.as_str(), Instrument::new(name, sound)?);
    }
    let mut channels = Vec::with_capacity(score.parts.len());
    for part in &score.parts {
        let Some(instrument) = instruments.get(part.sound.as_str()) else {
            let message = format!("The part {:?} uses a sound that does not exist.", part.id);
            return Err(ScoreError::score(message, "Add it to sounds."));
        };
        let own = notes.iter().filter(|note| note.part == part.id).collect();
        channels.push(Channel::new(part, instrument, own));
    }

    let frames = (score.duration * rate).round() as usize;
    let start = |note: &Note| ((note.time * rate).round() as usize).min(frames);
    let work: f64 = channels
        .iter()
        .flat_map(|channel| {
            channel
                .notes
                .iter()
                .map(move |note| (channel.instrument, note))
        })
        .map(|(instrument, note)| {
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
    let mut own = vec![0.0f64; frames];
    let mut sound = Vec::new();
    let mut trimmed = Vec::new();
    let mut energy = BTreeMap::new();
    for channel in &channels {
        let instrument = channel.instrument;
        let mut cut = false;
        own.fill(0.0);
        for (index, note) in channel.notes.iter().enumerate() {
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
            // Each note gets its own noise.
            let mut random = Random::new(score.seed, &format!("{}/noise/{index}", note.part));
            sound.clear();
            sound.resize(end - from, 0.0);
            instrument.play(&voice, note.velocity * LEVEL, &mut random, &mut sound)?;
            if wanted > end {
                let level = instrument.level((end - from) as f64 / rate, note.duration);
                cut |= level > AUDIBLE && channel.left + channel.right > 0.0;
                fade_out(&mut sound);
            }
            for (out, value) in own[from..end].iter_mut().zip(&sound) {
                *out += value;
            }
        }
        if cut {
            trimmed.push(channel.id.to_string());
        }
        for (i, value) in own.iter().enumerate() {
            left[i] += value * channel.left;
            right[i] += value * channel.right;
        }
        let power = |i: usize| own[i] * own[i];
        let level = if channel.left + channel.right > 0.0 {
            strength(frames, power)
        } else {
            strength(frames, |_| 0.0)
        };
        energy.insert(channel.id.to_string(), level);
    }
    let energy = Energy {
        rate: ENERGY_RATE,
        mix: strength(frames, |i| left[i] * left[i] + right[i] * right[i]),
        parts: energy,
    };

    let samples = left.iter().chain(&right);
    let peak = samples.fold(0.0f64, |max, v| max.max(v.abs()));
    // Turn a mix that is too loud down as a whole, so its sound does not change.
    let gain = if peak > LOUDEST { LOUDEST / peak } else { 1.0 };
    let finish = |side: Vec<f64>| side.into_iter().map(|v| (v * gain) as f32).collect();
    Ok(Audio {
        trimmed,
        energy,
        left: finish(left),
        right: finish(right),
        gain,
    })
}

/// One part's place in the mix.
struct Channel<'a> {
    id: &'a str,
    instrument: &'a Instrument,
    notes: Vec<&'a Note>,
    left: f64,
    right: f64,
}

impl<'a> Channel<'a> {
    /// Equal-power panning: a part keeps its loudness wherever it is, and the middle changes nothing.
    fn new(part: &'a Part, instrument: &'a Instrument, notes: Vec<&'a Note>) -> Self {
        let angle = (part.pan + 1.0) * FRAC_PI_4;
        Self {
            id: &part.id,
            instrument,
            notes,
            left: part.gain * SQRT_2 * libm::cos(angle).max(0.0),
            right: part.gain * SQRT_2 * libm::sin(angle).max(0.0),
        }
    }
}

/// The root mean square of each short stretch of sound, relative to the strongest one.
fn strength(frames: usize, power: impl Fn(usize) -> f64) -> Vec<f64> {
    let step = SAMPLE_RATE / ENERGY_RATE;
    let levels: Vec<f64> = (0..frames.div_ceil(step))
        .map(|n| {
            let range = n * step..((n + 1) * step).min(frames);
            let length = range.len() as f64;
            (range.map(&power).sum::<f64>() / length).sqrt()
        })
        .collect();
    let most = levels.iter().fold(0.0f64, |max, v| max.max(*v));
    let round = |v: f64| {
        if most > 0.0 {
            (v / most * 1000.0).round() / 1000.0
        } else {
            0.0
        }
    };
    levels.into_iter().map(round).collect()
}

/// Ends a sound at zero. A very short one uses half its length, so its start stays clear.
fn fade_out(sound: &mut [f64]) {
    let length = ((LAST_FADE * SAMPLE_RATE as f64) as usize).min(sound.len() / 2);
    for (i, value) in sound.iter_mut().rev().take(length).enumerate() {
        let x = i as f64 / length as f64;
        *value *= x * x * (3.0 - 2.0 * x);
    }
}
