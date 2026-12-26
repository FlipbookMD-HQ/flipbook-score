use serde::Deserialize;
use std::f64::consts::TAU;

pub const SAMPLE_RATE: usize = 48_000;
const MAX_SECONDS: f64 = 60.0;
const MAX_NOTES: usize = 100_000;

/// Notes with times in seconds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub duration: f64,
    pub notes: Vec<Note>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub time: f64,
    pub duration: f64,
    /// MIDI note number; 69 is A4, 440 Hz.
    pub pitch: f64,
    pub velocity: f64,
    /// -1 is left, 1 is right.
    #[serde(default)]
    pub pan: f64,
}

#[derive(Debug)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

#[derive(Debug, PartialEq)]
pub struct RenderError(pub String);

/// Renders notes from JSON.
pub fn render(json: &[u8]) -> Result<Audio, RenderError> {
    let input: Input = serde_json::from_slice(json).map_err(|e| RenderError(e.to_string()))?;
    check(&input)?;
    let frames = (input.duration * SAMPLE_RATE as f64).round() as usize;
    let mut left = vec![0.0f64; frames];
    let mut right = vec![0.0f64; frames];
    for note in &input.notes {
        play(note, &mut left, &mut right);
    }
    let peak = left
        .iter()
        .chain(&right)
        .fold(0.0f64, |max, v| max.max(v.abs()));
    // Turn a mix that is too loud down as a whole, so its sound does not change.
    let gain = if peak > 0.98 { 0.98 / peak } else { 1.0 };
    let finish = |samples: Vec<f64>| samples.into_iter().map(|v| (v * gain) as f32).collect();
    Ok(Audio {
        left: finish(left),
        right: finish(right),
    })
}

fn check(input: &Input) -> Result<(), RenderError> {
    let fail = |message: String| Err(RenderError(message));
    if !(input.duration > 0.0 && input.duration <= MAX_SECONDS) {
        return fail(format!(
            "duration must be more than 0 and at most {MAX_SECONDS} seconds"
        ));
    }
    if input.notes.len() > MAX_NOTES {
        return fail(format!("notes must have at most {MAX_NOTES} items"));
    }
    for (i, note) in input.notes.iter().enumerate() {
        let fields = [
            ("time", note.time, 0.0, MAX_SECONDS),
            ("duration", note.duration, 0.0, MAX_SECONDS),
            ("pitch", note.pitch, 0.0, 127.0),
            ("velocity", note.velocity, 0.0, 1.0),
            ("pan", note.pan, -1.0, 1.0),
        ];
        for (name, value, min, max) in fields {
            if !(min..=max).contains(&value) {
                return fail(format!("notes[{i}].{name} must be from {min} to {max}"));
            }
        }
    }
    Ok(())
}

const PARTIALS: usize = 6;
const LEVEL: f64 = 0.2;
const ATTACK: f64 = 0.005;
const RELEASE: f64 = 0.03;
const DECAY: f64 = 3.0;
/// Samples worked on together, small enough to stay in the processor's fastest memory.
const BLOCK: usize = 256;

/// sin(2πx), accurate to about 1e-9, which is below what 24-bit audio can hold. It has no branches
/// or calls, so the compiler can work on several samples at once.
#[inline(always)]
fn sine(turns: f64) -> f64 {
    let x = turns - turns.round_ties_even();
    let folded = x.abs().min(0.5 - x.abs()) * TAU;
    let z = folded * folded;
    let series = 1.0
        + z * (-1.0 / 6.0
            + z * (1.0 / 120.0
                + z * (-1.0 / 5040.0
                    + z * (1.0 / 362_880.0
                        + z * (-1.0 / 39_916_800.0 + z * (1.0 / 6_227_020_800.0))))));
    (folded * series).copysign(x)
}

/// A basic plucked sound: a short Fourier series that fades. Sound recipes replace it in US-52.
fn play(note: &Note, left: &mut [f64], right: &mut [f64]) {
    let rate = SAMPLE_RATE as f64;
    let freq = 440.0 * libm::pow(2.0, (note.pitch - 69.0) / 12.0);
    let start = (note.time * rate).round() as usize;
    let count = (note.duration * rate).round() as usize;
    let end = (start + count).min(left.len());
    if start >= end {
        return;
    }
    // Equal-power panning keeps the loudness the same across the stereo field.
    let angle = (note.pan + 1.0) * TAU / 8.0;
    let gain = note.velocity * LEVEL;
    let (gain_left, gain_right) = (gain * libm::cos(angle), gain * libm::sin(angle));
    let partials = (1..=PARTIALS)
        .map(|n| n as f64)
        .take_while(|n| freq * n < rate / 2.0)
        .count();
    let step = libm::exp(-DECAY / rate);
    let mut level = 1.0;
    let mut block = [0.0f64; BLOCK];
    let channels = left[start..end]
        .chunks_mut(BLOCK)
        .zip(right[start..end].chunks_mut(BLOCK));
    for (index, (l, r)) in channels.enumerate() {
        let offset = index * BLOCK;
        block.fill(0.0);
        for n in 1..=partials {
            let turns = freq * n as f64 / rate;
            let amount = 1.0 / n as f64;
            for (i, value) in block.iter_mut().enumerate() {
                *value += sine(turns * (offset + i) as u32 as f64) * amount;
            }
        }
        for (i, ((l, r), value)) in l.iter_mut().zip(r).zip(&block).enumerate() {
            let t = (offset + i) as f64 / rate;
            let fade = (t / ATTACK)
                .min((note.duration - t) / RELEASE)
                .clamp(0.0, 1.0);
            let sample = value * level * fade;
            level *= step;
            *l += sample * gain_left;
            *r += sample * gain_right;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_is_accurate() {
        for i in -20_000..=20_000 {
            let turns = i as f64 / 997.0;
            let error = (sine(turns) - (turns * TAU).sin()).abs();
            assert!(error < 1e-8, "{turns}: {error}");
        }
    }
}
