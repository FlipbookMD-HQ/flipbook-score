//! Filter, echo and reverb for a part. They run over the part's finished sound, in order.
//!
//! An effect remembers what it heard before. The next section can go on from that `Memory`, and then
//! has the same samples as the whole part. Without it, a section starts earlier by `reach`, and the
//! extra sound is dropped.

use crate::render::{BLOCK, SAMPLE_RATE};
use crate::sound::Filter;
use crate::tempo::Tempo;
use crate::ScoreError;
use serde::Deserialize;
use std::f64::consts::PI;

const RATE: f64 = SAMPLE_RATE as f64;
/// What an effect may still remember from before a section: 100 dB below the sound that caused it.
const FORGOTTEN: f64 = 1e-5;
/// Smaller values are zero. Without this, a tail ends in numbers that are slow to work with.
const NOTHING: f64 = 1e-30;
/// Seconds that the last sound takes to fade when the track ends.
const LAST_FADE: f64 = 0.3;
/// A quieter ending can be cut off without anybody hearing it, as for notes.
const AUDIBLE: f64 = 0.002;
/// Seconds after the end of the track in which a sound that goes on is looked for.
const LISTEN: f64 = 0.25;

#[derive(Debug, Clone, Deserialize)]
pub struct Effect {
    /// Keeps the settings, but changes nothing.
    #[serde(default)]
    pub bypass: bool,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    Filter {
        #[serde(rename = "type")]
        filter: Filter,
        cutoff: f64,
        q: f64,
    },
    /// `time` is in beats, so the repeats follow the tempo.
    Echo {
        time: f64,
        feedback: f64,
        mix: f64,
    },
    Reverb {
        size: f64,
        mix: f64,
    },
}

/// Seconds until the reverb is 60 dB quieter: from 0.3 to 6.
fn reverb_time(size: f64) -> f64 {
    0.3 * libm::pow(20.0, size)
}

impl Kind {
    /// Seconds before `time` from which the effect may still remember something.
    pub fn reach(&self, time: f64, tempo: &Tempo) -> f64 {
        match *self {
            Kind::Filter { cutoff, q, .. } => {
                let speed = 2.0 * PI * cutoff;
                let half = 0.5 / q;
                // The slower of the two ways in which it swings back.
                let fall = half - (half * half - 1.0).max(0.0).sqrt();
                -libm::log(FORGOTTEN) / (speed * fall)
            }
            Kind::Echo {
                time: beats,
                feedback,
                ..
            } => {
                let repeats = if feedback > 0.0 {
                    (libm::log(FORGOTTEN) / libm::log(feedback)).ceil() + 1.0
                } else {
                    1.0
                };
                time - earlier(tempo, time, beats * repeats) + 2.0 * BLOCK as f64 / RATE
            }
            Kind::Reverb { size, .. } => {
                reverb_time(size) * libm::log10(1.0 / FORGOTTEN) / 3.0 + 0.2
            }
        }
    }
}

/// The time that is `beats` before `time`. Before the song, the first tempo goes on.
fn earlier(tempo: &Tempo, time: f64, beats: f64) -> f64 {
    let beat = tempo.beat(time) - beats;
    if beat >= 0.0 {
        tempo.time(beat)
    } else {
        beat * tempo.time(1e-6) / 1e-6
    }
}

/// How many frames before `start` a chain has to begin. The effect that remembers longest decides;
/// the others only stretch it a little.
pub fn reach(effects: &[Effect], start: usize, tempo: &Tempo) -> usize {
    let at = start as f64 / RATE;
    let active = effects.iter().filter(|effect| !effect.bypass);
    let (sum, most) = active.fold((0.0f64, 0.0f64), |(sum, most), effect| {
        let reach = effect.kind.reach(at, tempo);
        (sum + reach, most.max(reach))
    });
    let seconds = most + 0.4 * (sum - most);
    ((seconds * RATE).ceil() as usize).min(start)
}

/// Whether any effect changes the sound.
pub fn is_active(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| !effect.bypass)
}

/// What every effect of a chain still holds after a section. An effect that has not played yet has
/// nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Memory(Vec<Vec<f64>>);

impl Memory {
    /// Reads what `to_bytes` wrote for the same chain.
    pub fn from_bytes(bytes: &[u8], effects: &[Effect]) -> Result<Self, ScoreError> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        let invalid = || {
            ScoreError::score(
                "The memory of the effects does not fit the part.",
                "Start without it.",
            )
        };
        let mut rest = bytes;
        let mut take = |length: usize| {
            let (taken, left) = rest.split_at_checked(length).ok_or_else(invalid)?;
            rest = left;
            Ok::<_, ScoreError>(taken)
        };
        let mut all = Vec::with_capacity(effects.len());
        for effect in effects {
            let head = take(8)?.try_into().map_err(|_| invalid())?;
            let count = usize::try_from(u64::from_le_bytes(head)).map_err(|_| invalid())?;
            let data = take(count.checked_mul(8).ok_or_else(invalid)?)?;
            let values = data.chunks_exact(8);
            let values = values.map(|v| f64::from_le_bytes(v.try_into().unwrap_or_default()));
            let values: Vec<f64> = values.collect();
            let fits = match effect.kind {
                Kind::Filter { .. } => count == 2,
                Kind::Echo { .. } => true,
                Kind::Reverb { .. } => count == REVERB_MEMORY,
            };
            if !(count == 0 || fits) || !values.iter().all(|v| v.is_finite()) {
                return Err(invalid());
            }
            all.push(values);
        }
        if rest.is_empty() {
            Ok(Self(all))
        } else {
            Err(invalid())
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for values in &self.0 {
            bytes.extend((values.len() as u64).to_le_bytes());
            bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        }
        bytes
    }
}

/// Runs a chain over `sound`, which starts at the frame `first` of the song and goes on from
/// `memory`.
pub fn apply(
    effects: &[Effect],
    memory: &mut Memory,
    first: usize,
    tempo: &Tempo,
    sound: &mut [f64],
) {
    memory.0.resize(effects.len(), Vec::new());
    for (effect, memory) in effects.iter().zip(&mut memory.0) {
        if effect.bypass {
            continue;
        }
        match effect.kind {
            Kind::Filter { filter, cutoff, q } => play_filter(filter, cutoff, q, memory, sound),
            Kind::Echo {
                time,
                feedback,
                mix,
            } => play_echo((time, feedback, mix), memory, first, tempo, sound),
            Kind::Reverb { size, mix } => play_reverb(size, mix, memory, sound),
        }
    }
}

/// Fades the end of a track with `frames` samples out. `sound` starts at the frame `first`.
pub fn fade_end(first: usize, frames: usize, sound: &mut [f64]) {
    let length = ((LAST_FADE * RATE) as usize).min(frames / 2);
    let start = (frames - length).saturating_sub(first);
    for (i, value) in sound.iter_mut().enumerate().skip(start) {
        let x = (frames - 1 - first - i) as f64 / length as f64;
        *value *= x * x * (3.0 - 2.0 * x);
    }
}

/// Whether the chain would still be heard after the track ends at `frames`.
pub fn rings(effects: &[Effect], mut memory: Memory, frames: usize, tempo: &Tempo) -> bool {
    let end = frames as f64 / RATE;
    let echoes = effects.iter().map(|effect| match effect.kind {
        Kind::Echo { time, .. } if !effect.bypass => time,
        _ => 0.0,
    });
    // Long enough for every echo to come back once.
    let length = tempo.time(tempo.beat(end) + echoes.sum::<f64>()) - end + LISTEN;
    let mut after = vec![0.0; (length * RATE) as usize];
    apply(effects, &mut memory, frames, tempo, &mut after);
    after.iter().any(|v| v.abs() > AUDIBLE)
}

#[inline(always)]
fn settle(value: f64) -> f64 {
    if value.abs() < NOTHING {
        0.0
    } else {
        value
    }
}

/// A state-variable filter, solved with the trapezoid rule, like the one for noise.
fn play_filter(filter: Filter, cutoff: f64, q: f64, memory: &mut Vec<f64>, sound: &mut [f64]) {
    let g = libm::tan(PI * cutoff.min(0.45 * RATE) / RATE);
    let scale = 1.0 / (1.0 + g * (g + 1.0 / q));
    memory.resize(2, 0.0);
    let (mut a, mut b) = (memory[0], memory[1]);
    for value in sound {
        let input = *value;
        let band = (a + g * (input - b)) * scale;
        let low = b + g * band;
        a = settle(2.0 * band - a);
        b = settle(2.0 * low - b);
        *value = match filter {
            Filter::Low => low,
            Filter::Band => band / q,
            Filter::High => input - band / q - low,
        };
    }
    memory.copy_from_slice(&[a, b]);
}

/// Repeats the sound after some beats. While the tempo changes, a repeat still lands on its beat, so
/// it is played a little faster or slower, as from a tape.
fn play_echo(
    (beats, feedback, mix): (f64, f64, f64),
    memory: &mut Vec<f64>,
    first: usize,
    tempo: &Tempo,
    sound: &mut [f64],
) {
    // Samples between a sound and its repeat, when the repeat is heard at `frame`.
    let delay = |frame: usize| {
        let time = frame as f64 / RATE;
        (time - earlier(tempo, time, beats)) * RATE
    };
    // The memory holds the newest samples that can still be repeated.
    let mut line = std::mem::take(memory);
    let before = line.len();
    line.resize(before + sound.len(), 0.0);
    // Blocks lie at fixed places in the song, so that every way of cutting it sounds the same.
    let mut block = first - first % BLOCK;
    let mut from = delay(block);
    while block < first + sound.len() {
        let to = delay(block + BLOCK);
        let steady = (to - from).abs() < 1e-6;
        for frame in block.max(first)..(block + BLOCK).min(first + sound.len()) {
            let i = before + frame - first;
            let echo = if steady {
                // Whole samples, so that a repeat loses nothing.
                let back = from.round() as usize;
                if i >= back {
                    line[i - back]
                } else {
                    0.0
                }
            } else {
                let x = (frame - block) as f64 / BLOCK as f64;
                // Counted from the start of the song, so that it is rounded the same in every
                // section.
                let place = frame as f64 - (from + (to - from) * x);
                between(&line[..i], first as i64 - before as i64, place)
            };
            let heard = sound[frame - first];
            line[i] = settle(heard + feedback * echo);
            sound[frame - first] = heard * (1.0 - mix) + echo * mix;
        }
        block += BLOCK;
        from = to;
    }
    let longest = (beats * 60.0 / tempo.slowest() * RATE) as usize + 2 * BLOCK;
    line.drain(..line.len().saturating_sub(longest));
    *memory = line;
}

/// The value at a place between samples, on a curve through its four neighbors.
/// `line` starts at the frame `start`.
fn between(line: &[f64], start: i64, place: f64) -> f64 {
    let whole = place.floor();
    let x = place - whole;
    let at = |offset: i64| {
        let i = whole as i64 - start + offset;
        usize::try_from(i)
            .ok()
            .and_then(|i| line.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    // Catmull-Rom.
    let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
    b + 0.5 * x * (c - a + x * (2.0 * a - 5.0 * b + 4.0 * c - d + x * (3.0 * (b - c) + d - a)))
}

/// Samples in each line of the reverb. They share no factor, so their repeats do not line up.
const LINES: [usize; 8] = [1123, 1361, 1597, 1867, 2131, 2437, 2741, 3089];
/// These smear a click before it reaches the lines.
const SMEAR: [usize; 4] = [113, 163, 269, 367];
const SMEAR_GAIN: f64 = 0.6;

const fn total(lengths: &[usize]) -> usize {
    let (mut sum, mut i) = (0, 0);
    while i < lengths.len() {
        sum += lengths[i];
        i += 1;
    }
    sum
}
/// The smears, then the lines, each from its oldest sample, then what dulls each line.
const REVERB_MEMORY: usize = total(&SMEAR) + total(&LINES) + LINES.len();

/// A feedback delay network: eight lines that feed each other without losing energy, except for the
/// part that `size` takes away. High tones fade faster, as in a room.
fn play_reverb(size: f64, mix: f64, memory: &mut Vec<f64>, sound: &mut [f64]) {
    let time = reverb_time(size);
    let keep = LINES.map(|length| libm::pow(10.0, -3.0 * length as f64 / RATE / time));
    // The same loudness for every size.
    let level = (1.0 - keep.iter().map(|k| k * k).sum::<f64>() / 8.0).sqrt();
    memory.resize(REVERB_MEMORY, 0.0);
    let mut rest = memory.as_slice();
    let mut take = |length: usize| {
        let (taken, left) = rest.split_at(length);
        rest = left;
        taken.to_vec()
    };
    let mut smears = SMEAR.map(&mut take);
    let mut lines = LINES.map(&mut take);
    let mut dull = take(LINES.len());
    let mut smear_places = [0usize; SMEAR.len()];
    let mut places = [0usize; LINES.len()];
    for value in sound {
        let mut input = *value;
        for (line, place) in smears.iter_mut().zip(&mut smear_places) {
            let old = line[*place];
            let new = settle(input + SMEAR_GAIN * old);
            line[*place] = new;
            input = old - SMEAR_GAIN * new;
            *place = if *place + 1 == line.len() {
                0
            } else {
                *place + 1
            };
        }
        let mut out = [0.0f64; LINES.len()];
        for n in 0..LINES.len() {
            let old = lines[n][places[n]];
            dull[n] = settle(old + 0.3 * (dull[n] - old));
            out[n] = dull[n] * keep[n];
        }
        let shared = out.iter().sum::<f64>() / 4.0;
        let mut wet = 0.0;
        for n in 0..LINES.len() {
            let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
            wet += sign * out[n];
            lines[n][places[n]] = input * sign + out[n] - shared;
            places[n] = if places[n] + 1 == LINES[n] {
                0
            } else {
                places[n] + 1
            };
        }
        *value = *value * (1.0 - mix) + wet * level * mix;
    }
    memory.clear();
    let all = smears.iter().zip(&smear_places);
    for (line, place) in all.chain(lines.iter().zip(&places)) {
        memory.extend_from_slice(&line[*place..]);
        memory.extend_from_slice(&line[..*place]);
    }
    memory.extend_from_slice(&dull);
}
