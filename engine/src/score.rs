use crate::effects::{Effect, Kind};
use crate::random::Random;
use crate::sound::Sound;
use crate::ScoreError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_SECONDS: f64 = 300.0;
pub const MAX_NOTES: usize = 100_000;
const MAX_PARTS: usize = 32;
/// The last beat of the longest track at the fastest tempo.
const MAX_BEAT: f64 = 1500.0;
const MAX_BLOCKS: usize = 64;
const MAX_EFFECTS: usize = 4;
const MAX_WRITTEN: usize = 4000;

/// A score as the TypeScript reader sends it: checked, with every default filled in.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Score {
    pub seed: u32,
    pub duration: f64,
    pub beats_per_bar: u32,
    pub tempo: Vec<TempoPoint>,
    pub scale: Scale,
    pub sounds: BTreeMap<String, Sound>,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    /// Jumps to the new tempo.
    Step,
    /// Moves to it gradually from the point before.
    Linear,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f64,
    pub curve: Curve,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scale {
    /// MIDI note number.
    pub root: i32,
    pub mode: Mode,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Major,
    Minor,
    HarmonicMinor,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    MajorPentatonic,
    MinorPentatonic,
    Blues,
    WholeTone,
    Chromatic,
}

impl Mode {
    /// Semitones above the root within one octave.
    pub fn intervals(self) -> &'static [i32] {
        match self {
            Mode::Major => &[0, 2, 4, 5, 7, 9, 11],
            Mode::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Mode::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Mode::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Mode::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Mode::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Mode::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Mode::MajorPentatonic => &[0, 2, 4, 7, 9],
            Mode::MinorPentatonic => &[0, 3, 5, 7, 10],
            Mode::Blues => &[0, 3, 5, 6, 7, 10],
            Mode::WholeTone => &[0, 2, 4, 6, 8, 10],
            Mode::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        }
    }
}

/// One stretch of beats where a part plays.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub from: f64,
    pub to: f64,
}

/// A note that somebody wrote by hand. Beats count from the start of the track.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Written {
    pub beat: f64,
    /// MIDI note number.
    pub pitch: i32,
    /// Beats until the key is released.
    pub length: f64,
    pub strength: f64,
}

/// A recording that plays instead of notes. The host reads the file.
#[derive(Debug, Deserialize)]
pub struct Recording {
    /// The beat where it starts.
    pub at: f64,
    /// The piece of the file that plays, in seconds.
    pub from: f64,
    pub to: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Part {
    pub id: String,
    pub sound: String,
    pub rhythm: Rhythm,
    pub melody: Melody,
    /// The beats where the part starts and stops. Without `to`, it plays until the track ends.
    pub from: f64,
    pub to: Option<f64>,
    pub gain: f64,
    /// From -1, left, to 1, right.
    pub pan: f64,
    /// Replaces the score's seed for this part.
    pub seed: Option<u32>,
    /// Replaces the id in the random numbers, so a renamed part or a copy keeps its music.
    pub seed_name: Option<String>,
    #[serde(default)]
    pub mute: bool,
    /// When there are any, the part plays only here, and starts its rules again in each one.
    #[serde(default)]
    pub blocks: Vec<Block>,
    /// Applied to the part's sound in order.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Replaces the rules and blocks, also when there are none.
    #[serde(default)]
    pub notes: Option<Vec<Written>>,
    #[serde(default)]
    pub audio: Option<Recording>,
}

impl Part {
    /// The part's own random numbers for one purpose, such as its melody.
    pub fn random(&self, seed: u32, purpose: &str) -> Random {
        let name = self.seed_name.as_ref().unwrap_or(&self.id);
        Random::new(self.seed.unwrap_or(seed), &format!("{name}/{purpose}"))
    }

    /// Where the part starts and stops in a track with `last` beats.
    pub fn spans(&self, last: f64) -> Vec<(f64, f64)> {
        if self.blocks.is_empty() {
            return vec![(self.from, self.to.map_or(last, |to| to.min(last)))];
        }
        let blocks = self.blocks.iter();
        blocks.map(|b| (b.from, b.to.min(last))).collect()
    }
}

#[derive(Debug, Deserialize)]
pub struct Rhythm {
    /// Beats from one step to the next.
    pub step: f64,
    /// How much of the time until the next hit a note fills.
    pub gate: f64,
    /// How likely each hit is to play.
    pub chance: f64,
    #[serde(flatten)]
    pub rule: RhythmRule,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "rule", rename_all = "lowercase")]
pub enum RhythmRule {
    Euclidean {
        pulses: usize,
        steps: usize,
        rotate: usize,
    },
    /// `x` plays, `X` plays louder and `.` rests.
    Steps { pattern: String },
}

#[derive(Debug, Deserialize)]
pub struct Melody {
    /// Octaves up or down from the scale's root.
    pub octave: i32,
    #[serde(flatten)]
    pub rule: MelodyRule,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "rule", rename_all = "lowercase")]
pub enum MelodyRule {
    Markov {
        order: u32,
        octaves: usize,
    },
    Logistic {
        r: f64,
        octaves: usize,
    },
    Lsystem {
        axiom: String,
        grammar: BTreeMap<char, String>,
        iterations: u32,
        octaves: usize,
    },
    /// MIDI note numbers, repeated from the start when they run out.
    Notes {
        notes: Vec<i32>,
    },
}

/// Times are in seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub part: String,
    pub time: f64,
    pub duration: f64,
    /// MIDI note number; 69 is A4, 440 Hz.
    pub pitch: i32,
    pub velocity: f64,
    /// Its place in the block or in the written notes, which chooses its noise.
    #[serde(skip)]
    pub index: usize,
    #[serde(skip)]
    pub beat: f64,
    /// Beats until the key is released, also when the track ends before that.
    #[serde(skip)]
    pub length: f64,
}

impl Score {
    /// The reader explains mistakes better. These checks keep the engine safe on its own.
    pub fn check(&self) -> Result<(), ScoreError> {
        let fail = |message: String| Err(ScoreError::score(message + ".", "Change the value."));
        let within = |name: String, value: f64, min: f64, max: f64| {
            if (min..=max).contains(&value) {
                Ok(())
            } else {
                fail(format!("{name} must be from {min} to {max}"))
            }
        };
        if self.duration <= 0.0 {
            return fail("duration must be more than 0".into());
        }
        within("duration".into(), self.duration, 0.0, MAX_SECONDS)?;
        within("tempo".into(), self.tempo.len() as f64, 1.0, 64.0)?;
        for (i, point) in self.tempo.iter().enumerate() {
            within(format!("tempo[{i}].bpm"), point.bpm, 20.0, 300.0)?;
            within(format!("tempo[{i}].beat"), point.beat, 0.0, MAX_BEAT)?;
        }
        if self.tempo[0].beat != 0.0 || self.tempo.windows(2).any(|w| w[0].beat >= w[1].beat) {
            return fail("tempo must start at beat 0 and go up".into());
        }
        within("beatsPerBar".into(), self.beats_per_bar.into(), 1.0, 16.0)?;
        within("scale.root".into(), self.scale.root.into(), 0.0, 127.0)?;
        within(
            "parts".into(),
            self.parts.len() as f64,
            1.0,
            MAX_PARTS as f64,
        )?;
        for (i, part) in self.parts.iter().enumerate() {
            let Part { rhythm, melody, .. } = part;
            let at = |field: &str| format!("parts[{i}].{field}");
            within(at("gain"), part.gain, 0.0, 4.0)?;
            within(at("pan"), part.pan, -1.0, 1.0)?;
            within(at("from"), part.from, 0.0, MAX_BEAT)?;
            if part.to.is_some_and(|to| to.is_nan() || to <= part.from) {
                return fail(at("to") + " must be after from");
            }
            within(
                at("blocks"),
                part.blocks.len() as f64,
                0.0,
                MAX_BLOCKS as f64,
            )?;
            let mut free = 0.0;
            for block in &part.blocks {
                // Written so that a value that is not a number fails too.
                if !(block.from >= free && block.to > block.from && block.to <= MAX_BEAT) {
                    return fail(at("blocks") + " must be in order, without overlaps");
                }
                free = block.to;
            }
            let count = part.effects.len() as f64;
            within(at("effects"), count, 0.0, MAX_EFFECTS as f64)?;
            for (n, effect) in part.effects.iter().enumerate() {
                let at = |field: &str| format!("parts[{i}].effects[{n}].{field}");
                match effect.kind {
                    Kind::Filter { cutoff, q, .. } => {
                        within(at("cutoff"), cutoff, 20.0, 20_000.0)?;
                        within(at("q"), q, 0.1, 20.0)?;
                    }
                    Kind::Echo {
                        time,
                        feedback,
                        mix,
                    } => {
                        within(at("time"), time, 0.05, 4.0)?;
                        within(at("feedback"), feedback, 0.0, 0.9)?;
                        within(at("mix"), mix, 0.0, 1.0)?;
                    }
                    Kind::Reverb { size, mix } => {
                        within(at("size"), size, 0.0, 1.0)?;
                        within(at("mix"), mix, 0.0, 1.0)?;
                    }
                }
            }
            if let Some(audio) = &part.audio {
                within(at("audio.at"), audio.at, 0.0, MAX_BEAT)?;
                within(at("audio.from"), audio.from, 0.0, MAX_SECONDS)?;
                if audio
                    .to
                    .is_some_and(|to| !(to > audio.from && to <= MAX_SECONDS))
                {
                    return fail(at("audio.to") + " must be after from");
                }
            }
            let written = part.notes.as_deref().unwrap_or_default();
            within(at("notes"), written.len() as f64, 0.0, MAX_WRITTEN as f64)?;
            for (n, note) in written.iter().enumerate() {
                let at = |field: &str| format!("parts[{i}].notes[{n}].{field}");
                within(at("beat"), note.beat, 0.0, MAX_BEAT)?;
                within(at("note"), note.pitch.into(), 0.0, 127.0)?;
                within(at("strength"), note.strength, 0.0, 1.0)?;
                if !(note.length > 0.0 && note.length <= MAX_BEAT) {
                    return fail(at("length") + " must be more than 0");
                }
            }
            within(at("rhythm.step"), rhythm.step, 0.0625, 16.0)?;
            within(at("rhythm.gate"), rhythm.gate, 0.05, 1.0)?;
            within(at("rhythm.chance"), rhythm.chance, 0.0, 1.0)?;
            match &rhythm.rule {
                RhythmRule::Euclidean { pulses, steps, .. } => {
                    within(at("rhythm.steps"), *steps as f64, 1.0, 64.0)?;
                    within(at("rhythm.pulses"), *pulses as f64, 0.0, *steps as f64)?;
                }
                RhythmRule::Steps { pattern } => {
                    within(at("rhythm.pattern"), pattern.len() as f64, 1.0, 256.0)?;
                    if !pattern.chars().all(|c| "xX.".contains(c)) {
                        return fail(at("rhythm.pattern") + " must use only x, X and .");
                    }
                }
            }
            within(at("melody.octave"), melody.octave.into(), -4.0, 4.0)?;
            match &melody.rule {
                MelodyRule::Markov { order, octaves } => {
                    within(at("melody.order"), (*order).into(), 1.0, 2.0)?;
                    within(at("melody.octaves"), *octaves as f64, 1.0, 4.0)?;
                }
                MelodyRule::Logistic { r, octaves } => {
                    within(at("melody.r"), *r, 3.0, 4.0)?;
                    within(at("melody.octaves"), *octaves as f64, 1.0, 4.0)?;
                }
                MelodyRule::Lsystem {
                    iterations,
                    octaves,
                    ..
                } => {
                    within(at("melody.iterations"), (*iterations).into(), 0.0, 12.0)?;
                    within(at("melody.octaves"), *octaves as f64, 1.0, 4.0)?;
                }
                MelodyRule::Notes { notes } => {
                    within(at("melody.notes"), notes.len() as f64, 1.0, 1000.0)?;
                    if !notes.iter().all(|n| (0..=127).contains(n)) {
                        return fail(at("melody.notes") + " must be from 0 to 127");
                    }
                }
            }
        }
        Ok(())
    }
}
