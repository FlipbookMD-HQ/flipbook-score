use crate::effects::{self, Memory};
use crate::random::Random;
use crate::score::{Note, Part, Recording, Score};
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
/// Samples that a recording takes to fade at an end that was cut: 5 ms.
const CUT_FADE: usize = SAMPLE_RATE / 200;
/// Samples that one energy value describes.
const ENERGY_STEP: usize = SAMPLE_RATE / ENERGY_RATE;
/// Sine waves times seconds, for each minute of a track. This takes about 20 seconds to play.
const MAX_WORK: f64 = 120_000.0;
/// How many parts to name when a score is too heavy.
const HEAVIEST: usize = 3;

#[derive(Debug)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// How much a mix that was too loud was turned down, or 1.
    pub gain: f64,
    /// The parts with notes that had to be faded out because the track ended.
    pub trimmed: Vec<String>,
    /// The parts with effects that still sounded when the track ended, and were faded out.
    pub ringing: Vec<String>,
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

/// The score's parts with their notes, ready to play.
struct Stage<'a> {
    score: &'a Score,
    tempo: &'a Tempo,
    frames: usize,
    channels: Vec<Channel<'a>>,
}

pub type Instruments<'a> = BTreeMap<&'a str, Instrument>;

pub fn instruments(score: &Score) -> Result<Instruments<'_>, ScoreError> {
    let sounds = score.sounds.iter();
    sounds
        .map(|(name, sound)| Ok((name.as_str(), Instrument::new(name, sound)?)))
        .collect()
}

impl<'a> Stage<'a> {
    fn new(
        score: &'a Score,
        tempo: &'a Tempo,
        notes: &'a [Note],
        instruments: &'a Instruments,
    ) -> Result<Self, ScoreError> {
        let mut channels = Vec::with_capacity(score.parts.len());
        for part in &score.parts {
            let Some(instrument) = instruments.get(part.sound.as_str()) else {
                let message = format!("The part {:?} uses a sound that does not exist.", part.id);
                return Err(ScoreError::score(message, "Add it to sounds."));
            };
            let own = notes.iter().filter(|note| note.part == part.id).collect();
            channels.push(Channel::new(part, instrument, own));
        }
        let frames = frames(score);
        let stage = Self {
            score,
            tempo,
            frames,
            channels,
        };
        stage.check_work()?;
        Ok(stage)
    }

    fn start(&self, note: &Note) -> usize {
        ((note.time * SAMPLE_RATE as f64).round() as usize).min(self.frames)
    }

    fn check_work(&self) -> Result<(), ScoreError> {
        let mut work: Vec<(f64, &str)> = self
            .channels
            .iter()
            .map(|channel| {
                // Not in whole numbers: in WebAssembly they have 32 bits, and a heavy score has more.
                let seconds: f64 = (channel.notes.iter())
                    .map(|note| {
                        let length = channel.instrument.frames(note.duration);
                        length.min(self.frames - self.start(note)) as f64 / SAMPLE_RATE as f64
                    })
                    .sum();
                let waves = channel.instrument.waves() as f64;
                (seconds * waves, channel.part.id.as_str())
            })
            .collect();
        let most = MAX_WORK * (self.score.duration / 60.0).max(1.0);
        if work.iter().map(|(waves, _)| waves).sum::<f64>() <= most {
            return Ok(());
        }
        work.sort_by(|a, b| b.0.total_cmp(&a.0));
        let names: Vec<String> = (work.iter().take(HEAVIEST))
            .filter(|(waves, _)| *waves > 0.0)
            .map(|(_, id)| format!("{id:?}"))
            .collect();
        Err(ScoreError::score(
            format!(
                "The score is too heavy to play. The most work is in: {}.",
                names.join(", ")
            ),
            "Use shorter releases, fewer partials or fewer notes.",
        ))
    }

    /// Adds a stretch of one part to `own`, which starts at the frame `first`, before its volume and
    /// position. Every sample is the same as when the whole part is played. Returns whether a note
    /// that could still be heard was cut off by the end of the track.
    fn play(
        &self,
        channel: &Channel,
        first: usize,
        audio: &[f32],
        own: &mut [f64],
    ) -> Result<bool, ScoreError> {
        if let Some(recording) = &channel.part.audio {
            self.play_recording(recording, first, audio, own)?;
            return Ok(false);
        }
        let last = first + own.len();
        let instrument = channel.instrument;
        let mut sound = Vec::new();
        let mut cut = false;
        for note in &channel.notes {
            let from = self.start(note);
            let wanted = from + instrument.frames(note.duration);
            let mut end = wanted.min(self.frames);
            if end <= first || from >= last {
                continue;
            }
            let ends_with_track = wanted > end;
            if !ends_with_track {
                // Nothing after this stretch is needed, except to finish the block of samples that it
                // ends in, because values glide to the end of a block. A note that fades at the end
                // of the track is always whole, because its fade depends on its length.
                end = end.min(from + (last - from).next_multiple_of(BLOCK));
            }
            // Each note gets its own noise.
            let mut random =
                (channel.part).random(self.score.seed, &format!("noise/{}", note.index));
            sound.clear();
            sound.resize(end - from, 0.0);
            let voice = voice(note, self.tempo);
            instrument.play(&voice, note.velocity * LEVEL, &mut random, &mut sound)?;
            if ends_with_track {
                let length = (end - from) as f64 / SAMPLE_RATE as f64;
                cut |= instrument.level(length, note.duration) > AUDIBLE;
                fade_out(&mut sound);
            }
            let (start, end) = (from.max(first), end.min(last));
            let heard = &sound[start - from..end - from];
            for (out, value) in own[start - first..end - first].iter_mut().zip(heard) {
                *out += value;
            }
        }
        Ok(cut)
    }
}

/// The samples of its file that a recording needs for the frames `range` of the track, and the frame
/// where it starts.
#[derive(Debug, PartialEq, Serialize)]
pub struct AudioRange {
    pub from: usize,
    pub to: usize,
    pub start: usize,
}

fn at_rate(seconds: f64) -> usize {
    (seconds * SAMPLE_RATE as f64).round() as usize
}

impl Recording {
    fn range(&self, tempo: &Tempo, first: usize, last: usize) -> AudioRange {
        let start = at_rate(tempo.time(self.at));
        let begin = at_rate(self.from);
        let end = self.to.map_or(usize::MAX, at_rate);
        let place = |frame: usize| (begin + frame.saturating_sub(start)).min(end);
        AudioRange {
            from: place(first),
            to: if last > start { place(last) } else { begin },
            start,
        }
    }
}

impl Stage<'_> {
    /// `audio` is what `Recording::range` names, or as much of it as the file has.
    fn play_recording(
        &self,
        recording: &Recording,
        first: usize,
        audio: &[f32],
        own: &mut [f64],
    ) -> Result<(), ScoreError> {
        let range = recording.range(self.tempo, first, first + own.len());
        if audio.len() > range.to.saturating_sub(range.from) {
            return Err(ScoreError::score(
                "The recording has more samples than the section needs.",
                "Give only the samples of its range.",
            ));
        }
        let begin = at_rate(recording.from);
        let offset = range.start.saturating_sub(first);
        // An end that was cut in the middle of a wave would click.
        let cut = |from_edge: usize| (from_edge as f64 / CUT_FADE as f64).min(1.0);
        for (i, (out, value)) in own.iter_mut().skip(offset).zip(audio).enumerate() {
            let place = range.from + i;
            let mut gain = 1.0;
            if recording.from > 0.0 {
                gain *= cut(place - begin);
            }
            if let Some(to) = recording.to {
                gain *= cut(at_rate(to) - 1 - place);
            }
            *out = if value.is_finite() {
                f64::from(*value) * gain
            } else {
                0.0
            };
        }
        effects::fade_end(first, self.frames, own);
        Ok(())
    }
}

/// The samples of its recording that a stretch of a part needs, with those that its effects need.
pub fn audio_range(
    score: &Score,
    tempo: &Tempo,
    id: &str,
    range: std::ops::Range<usize>,
) -> Result<AudioRange, ScoreError> {
    let part = part(score, id)?;
    let Some(recording) = &part.audio else {
        let message = format!("The part {id:?} has no recording.");
        return Err(ScoreError::score(message, "Use a part with audio."));
    };
    let first = range.start - effects::reach(&part.effects, range.start, tempo);
    Ok(recording.range(tempo, first, range.end.min(frames(score))))
}

fn voice<'a>(note: &Note, tempo: &'a Tempo) -> Voice<'a> {
    Voice {
        freq: 440.0 * libm::pow(2.0, f64::from(note.pitch - 69) / 12.0),
        velocity: note.velocity,
        gate: note.duration,
        time: note.time,
        tempo,
    }
}

/// Finds what would stop the score from playing, without making any sound. A formula can still
/// fail later, while a note plays.
pub fn check(score: &Score, tempo: &Tempo, notes: &[Note]) -> Result<(), ScoreError> {
    Stage::new(score, tempo, notes, &instruments(score)?).map(|_| ())
}

/// A stretch of one part alone, in mono, before its volume and position.
#[derive(Debug, PartialEq)]
pub struct Section {
    pub samples: Vec<f32>,
    /// The loudest moment.
    pub peak: f64,
    /// How strong each short stretch is. `Energy` compares these with the strongest of the track.
    pub power: Vec<f64>,
}

/// Plays the frames `range` of one part. The start must be where an energy value starts.
pub fn render_section(
    score: &Score,
    tempo: &Tempo,
    notes: &[Note],
    id: &str,
    range: std::ops::Range<usize>,
    audio: &[f32],
) -> Result<Section, ScoreError> {
    let instruments = instruments(score)?;
    let stage = Stage::new(score, tempo, notes, &instruments)?;
    let Some(channel) = stage.channels.iter().find(|channel| channel.part.id == id) else {
        let message = format!("The part {id:?} does not exist.");
        return Err(ScoreError::score(message, "Use the id of a part."));
    };
    let end = range.end.min(stage.frames);
    if range.start >= end || !range.start.is_multiple_of(ENERGY_STEP) {
        return Err(ScoreError::score(
            "The section cannot be played.",
            format!("Start inside the track, at a multiple of {ENERGY_STEP} samples."),
        ));
    }
    let effects = &channel.part.effects;
    // Effects remember what came before, so they start earlier. The extra sound is dropped.
    let extra = effects::reach(effects, range.start, tempo);
    let first = range.start - extra;
    let mut own = vec![0.0f64; end - first];
    stage.play(channel, first, audio, &mut own)?;
    if effects::is_active(effects) {
        effects::apply(effects, &mut Memory::default(), first, tempo, &mut own);
        effects::fade_end(first, stage.frames, &mut own);
        own.drain(..extra);
    }
    Ok(Section::new(own))
}

impl Section {
    fn new(own: Vec<f64>) -> Self {
        Self {
            peak: own.iter().fold(0.0, |max, v| v.abs().max(max)),
            power: strength(own.len(), |i| own[i] * own[i]),
            samples: own.into_iter().map(|v| v as f32).collect(),
        }
    }
}

/// Where to begin so that the effects of a part sound right at `start`: at the earliest there, and
/// at the latest at the start of the track.
pub fn effects_start(
    score: &Score,
    tempo: &Tempo,
    id: &str,
    start: usize,
) -> Result<usize, ScoreError> {
    Ok(start - effects::reach(&part(score, id)?.effects, start, tempo))
}

/// Adds a part's effects to a stretch of its sound that starts at the frame `first`. `memory` is
/// what the stretch before it returned, or empty.
pub fn play_effects(
    score: &Score,
    tempo: &Tempo,
    id: &str,
    first: usize,
    samples: &[f32],
    memory: &[u8],
) -> Result<(Section, Vec<u8>), ScoreError> {
    let effects = &part(score, id)?.effects;
    let frames = frames(score);
    if first + samples.len() > frames {
        return Err(ScoreError::score(
            "The sound is longer than the track.",
            "End inside the track.",
        ));
    }
    let mut memory = Memory::from_bytes(memory, effects)?;
    let mut own: Vec<f64> = samples.iter().map(|v| f64::from(*v)).collect();
    if effects::is_active(effects) {
        effects::apply(effects, &mut memory, first, tempo, &mut own);
        effects::fade_end(first, frames, &mut own);
    }
    Ok((Section::new(own), memory.to_bytes()))
}

fn part<'a>(score: &'a Score, id: &str) -> Result<&'a Part, ScoreError> {
    score
        .parts
        .iter()
        .find(|part| part.id == id)
        .ok_or_else(|| {
            let message = format!("The part {id:?} does not exist.");
            ScoreError::score(message, "Use the id of a part.")
        })
}

fn frames(score: &Score) -> usize {
    at_rate(score.duration)
}

/// Plays one note until its release ends, in mono.
pub fn render_note(
    score: &Score,
    tempo: &Tempo,
    sound: &str,
    note: &Note,
) -> Result<Vec<f32>, ScoreError> {
    let Some(found) = score.sounds.get(sound) else {
        let message = format!("The sound {sound:?} does not exist.");
        return Err(ScoreError::score(message, "Use the name of a sound."));
    };
    let instrument = Instrument::new(sound, found)?;
    let mut out = vec![0.0f64; instrument.frames(note.duration)];
    let mut random = Random::new(score.seed, &format!("{sound}/try"));
    instrument.play(
        &voice(note, tempo),
        note.velocity * LEVEL,
        &mut random,
        &mut out,
    )?;
    Ok(out.into_iter().map(|v| v as f32).collect())
}

/// Plays the notes into stereo audio of exactly the score's length, one part at a time.
pub struct Mixer<'a> {
    stage: Stage<'a>,
    next: usize,
    left: Vec<f64>,
    right: Vec<f64>,
    own: Vec<f64>,
    trimmed: Vec<String>,
    ringing: Vec<String>,
    energy: BTreeMap<String, Vec<f64>>,
}

impl<'a> Mixer<'a> {
    pub fn new(
        score: &'a Score,
        tempo: &'a Tempo,
        notes: &'a [Note],
        instruments: &'a Instruments,
    ) -> Result<Self, ScoreError> {
        let stage = Stage::new(score, tempo, notes, instruments)?;
        let frames = stage.frames;
        Ok(Self {
            stage,
            next: 0,
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            own: vec![0.0; frames],
            trimmed: Vec::new(),
            ringing: Vec::new(),
            energy: BTreeMap::new(),
        })
    }

    /// Adds the next part. Returns false when there is none left. `audio` is what the part needs of its
    /// recording.
    pub fn step(&mut self, audio: &[f32]) -> Result<bool, ScoreError> {
        let Some(channel) = self.stage.channels.get(self.next) else {
            return Ok(false);
        };
        self.next += 1;
        self.own.fill(0.0);
        let own = &mut self.own;
        let heard = channel.left + channel.right > 0.0;
        if self.stage.play(channel, 0, audio, own)? && heard {
            self.trimmed.push(channel.part.id.clone());
        }
        let effects = &channel.part.effects;
        if effects::is_active(effects) {
            let (tempo, frames) = (self.stage.tempo, self.stage.frames);
            let mut memory = Memory::default();
            effects::apply(effects, &mut memory, 0, tempo, own);
            effects::fade_end(0, frames, own);
            if heard && effects::rings(effects, memory, frames, tempo) {
                self.ringing.push(channel.part.id.clone());
            }
        }
        for (i, value) in own.iter().enumerate() {
            self.left[i] += value * channel.left;
            self.right[i] += value * channel.right;
        }
        let level = if heard {
            strength(own.len(), |i| own[i] * own[i])
        } else {
            strength(own.len(), |_| 0.0)
        };
        self.energy.insert(channel.part.id.clone(), relative(level));
        Ok(true)
    }

    /// The mix of every part that was added.
    pub fn finish(self) -> Audio {
        let Self { left, right, .. } = self;
        let mix = strength(left.len(), |i| left[i] * left[i] + right[i] * right[i]);
        let samples = left.iter().chain(&right);
        let peak = samples.fold(0.0f64, |max, v| max.max(v.abs()));
        // Turn a mix that is too loud down as a whole, so its sound does not change.
        let gain = if peak > LOUDEST { LOUDEST / peak } else { 1.0 };
        let finish = |side: Vec<f64>| side.into_iter().map(|v| (v * gain) as f32).collect();
        Audio {
            trimmed: self.trimmed,
            ringing: self.ringing,
            energy: Energy {
                rate: ENERGY_RATE,
                mix: relative(mix),
                parts: self.energy,
            },
            left: finish(left),
            right: finish(right),
            gain,
        }
    }
}

/// One part's place in the mix.
struct Channel<'a> {
    part: &'a Part,
    instrument: &'a Instrument,
    notes: Vec<&'a Note>,
    left: f64,
    right: f64,
}

impl<'a> Channel<'a> {
    /// Equal-power panning: a part keeps its loudness wherever it is, and the middle changes nothing.
    fn new(part: &'a Part, instrument: &'a Instrument, notes: Vec<&'a Note>) -> Self {
        let angle = (part.pan + 1.0) * FRAC_PI_4;
        let gain = if part.mute { 0.0 } else { part.gain };
        Self {
            part,
            instrument,
            notes,
            left: gain * SQRT_2 * libm::cos(angle).max(0.0),
            right: gain * SQRT_2 * libm::sin(angle).max(0.0),
        }
    }
}

/// The root mean square of each short stretch of sound.
fn strength(frames: usize, power: impl Fn(usize) -> f64) -> Vec<f64> {
    (0..frames.div_ceil(ENERGY_STEP))
        .map(|n| {
            let range = n * ENERGY_STEP..((n + 1) * ENERGY_STEP).min(frames);
            let length = range.len() as f64;
            (range.map(&power).sum::<f64>() / length).sqrt()
        })
        .collect()
}

/// Compares every value with the strongest one.
fn relative(levels: Vec<f64>) -> Vec<f64> {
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
