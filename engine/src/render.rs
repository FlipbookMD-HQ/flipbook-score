use crate::score::Note;
use std::f64::consts::TAU;

pub const SAMPLE_RATE: usize = 48_000;

#[derive(Debug)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// Plays the notes into stereo audio of exactly `duration` seconds.
pub fn render(duration: f64, notes: &[Note]) -> Audio {
    let frames = (duration * SAMPLE_RATE as f64).round() as usize;
    let mut mix = vec![0.0f64; frames];
    for note in notes {
        play(note, &mut mix);
    }
    let peak = mix.iter().fold(0.0f64, |max, v| max.max(v.abs()));
    // Turn a mix that is too loud down as a whole, so its sound does not change.
    let gain = if peak > 0.98 { 0.98 / peak } else { 1.0 };
    let left: Vec<f32> = mix.into_iter().map(|v| (v * gain) as f32).collect();
    // Every part is in the middle until US-53 adds stereo positions.
    let right = left.clone();
    Audio { left, right }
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
fn play(note: &Note, mix: &mut [f64]) {
    let rate = SAMPLE_RATE as f64;
    let freq = 440.0 * libm::pow(2.0, f64::from(note.pitch - 69) / 12.0);
    let start = (note.time * rate).round() as usize;
    let count = (note.duration * rate).round() as usize;
    let end = (start + count).min(mix.len());
    if start >= end {
        return;
    }
    let gain = note.velocity * LEVEL;
    let partials = (1..=PARTIALS)
        .map(|n| n as f64)
        .take_while(|n| freq * n < rate / 2.0)
        .count();
    let step = libm::exp(-DECAY / rate);
    let mut level = 1.0;
    let mut block = [0.0f64; BLOCK];
    for (index, out) in mix[start..end].chunks_mut(BLOCK).enumerate() {
        let offset = index * BLOCK;
        block.fill(0.0);
        for n in 1..=partials {
            let turns = freq * n as f64 / rate;
            let amount = 1.0 / n as f64;
            for (i, value) in block.iter_mut().enumerate() {
                *value += sine(turns * (offset + i) as u32 as f64) * amount;
            }
        }
        for (i, (out, value)) in out.iter_mut().zip(&block).enumerate() {
            let t = (offset + i) as f64 / rate;
            let fade = (t / ATTACK)
                .min((note.duration - t) / RELEASE)
                .clamp(0.0, 1.0);
            *out += value * level * fade * gain;
            level *= step;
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
