//! Filter, echo and reverb for a part. They run over the part's finished sound, in order.
//!
//! An effect remembers what it heard before. To play a section alone, it starts earlier by `reach`,
//! and the extra sound is dropped.

use crate::render::{BLOCK, SAMPLE_RATE};
use crate::sound::Filter;
use crate::tempo::Tempo;
use serde::Deserialize;
use std::f64::consts::PI;

const RATE: f64 = SAMPLE_RATE as f64;
/// What an effect may still remember from before a section: 100 dB below the sound that caused it.
const FORGOTTEN: f64 = 1e-5;
/// Smaller values are zero. Without this, a tail ends in numbers that are slow to work with.
const NOTHING: f64 = 1e-30;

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
    let seconds = most + 0.25 * (sum - most);
    ((seconds * RATE).ceil() as usize).min(start)
}

/// Runs a chain over `sound`, which starts at the frame `first` of the song.
pub fn apply(effects: &[Effect], first: usize, tempo: &Tempo, sound: &mut [f64]) {
    for effect in effects.iter().filter(|effect| !effect.bypass) {
        match effect.kind {
            Kind::Filter { filter, cutoff, q } => play_filter(filter, cutoff, q, sound),
            Kind::Echo {
                time,
                feedback,
                mix,
            } => play_echo(time, feedback, mix, first, tempo, sound),
            Kind::Reverb { size, mix } => play_reverb(size, mix, sound),
        }
    }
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
fn play_filter(filter: Filter, cutoff: f64, q: f64, sound: &mut [f64]) {
    let g = libm::tan(PI * cutoff.min(0.45 * RATE) / RATE);
    let scale = 1.0 / (1.0 + g * (g + 1.0 / q));
    let (mut a, mut b) = (0.0f64, 0.0f64);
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
}

fn play_echo(beats: f64, feedback: f64, mix: f64, first: usize, tempo: &Tempo, sound: &mut [f64]) {
    // Samples between a sound and its repeat, when the repeat is heard at `frame`.
    let delay = |frame: usize| {
        let time = frame as f64 / RATE;
        (time - earlier(tempo, time, beats)) * RATE
    };
    let mut line = vec![0.0f64; sound.len()];
    let mut from = delay(first);
    for start in (0..sound.len()).step_by(BLOCK) {
        let end = (start + BLOCK).min(sound.len());
        let to = delay(first + start + BLOCK);
        let steady = (to - from).abs() < 1e-6;
        for i in start..end {
            let echo = if steady {
                // Whole samples, so that a repeat loses nothing.
                let back = from.round() as usize;
                if i >= back {
                    line[i - back]
                } else {
                    0.0
                }
            } else {
                let x = (i - start) as f64 / BLOCK as f64;
                between(&line[..i], i as f64 - (from + (to - from) * x))
            };
            let heard = sound[i];
            line[i] = settle(heard + feedback * echo);
            sound[i] = heard * (1.0 - mix) + echo * mix;
        }
        from = to;
    }
}

/// The value at a place between samples, on a curve through its four neighbors.
fn between(line: &[f64], place: f64) -> f64 {
    let whole = place.floor();
    let x = place - whole;
    let at = |offset: i64| {
        let i = whole as i64 + offset;
        usize::try_from(i)
            .ok()
            .and_then(|i| line.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
    b + 0.5 * x * (c - a + x * (2.0 * a - 5.0 * b + 4.0 * c - d + x * (3.0 * (b - c) + d - a)))
}

/// Samples in each line of the reverb. They share no factor, so their repeats do not line up.
const LINES: [usize; 8] = [1123, 1361, 1597, 1867, 2131, 2437, 2741, 3089];
/// These smear a click before it reaches the lines.
const SMEAR: [usize; 4] = [113, 163, 269, 367];
const SMEAR_GAIN: f64 = 0.6;

/// A feedback delay network: eight lines that feed each other without losing energy, except for the
/// part that `size` takes away. High tones fade faster, as in a room.
fn play_reverb(size: f64, mix: f64, sound: &mut [f64]) {
    let time = reverb_time(size);
    let keep = LINES.map(|length| libm::pow(10.0, -3.0 * length as f64 / RATE / time));
    // The same loudness for every size.
    let level = (1.0 - keep.iter().map(|k| k * k).sum::<f64>() / 8.0).sqrt();
    let mut lines = LINES.map(|length| vec![0.0f64; length]);
    let mut places = [0usize; 8];
    let mut smears = SMEAR.map(|length| vec![0.0f64; length]);
    let mut smear_places = [0usize; 4];
    let mut dull = [0.0f64; 8];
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
        let mut out = [0.0f64; 8];
        for n in 0..8 {
            let old = lines[n][places[n]];
            dull[n] = settle(old + 0.3 * (dull[n] - old));
            out[n] = dull[n] * keep[n];
        }
        let shared = out.iter().sum::<f64>() / 4.0;
        let mut wet = 0.0;
        for n in 0..8 {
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
}
