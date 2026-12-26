//! Sound recipes, and the generators that play them.

use crate::formula::{Formula, Vars};
use crate::random::Random;
use crate::render::{BLOCK, SAMPLE_RATE};
use crate::tempo::Tempo;
use crate::ScoreError;
use serde::Deserialize;
use std::f64::consts::{PI, TAU};

const RATE: f64 = SAMPLE_RATE as f64;
const NYQUIST: f64 = RATE / 2.0;
/// Shorter fades than these would click.
const MIN_ATTACK: f64 = 0.001;
const MIN_RELEASE: f64 = 0.005;

#[derive(Debug, Deserialize)]
pub struct Sound {
    pub envelope: Envelope,
    /// Semitones added to the note.
    pub pitch: Option<Value>,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    /// A Fourier series: the strength of the note's frequency times 1, 2, 3 and so on.
    Additive { partials: Vec<Value> },
    /// One wave bends another. `index` is how far, and `ratio` is how fast.
    Fm { ratio: f64, index: Value },
    /// Damped springs, one for each mode. `decay` is the first one's time to fall by 60 dB.
    Resonator { modes: Vec<f64>, decay: f64 },
    /// Random samples through a filter.
    Noise {
        filter: Filter,
        cutoff: Value,
        q: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    Low,
    Band,
    High,
}

/// A number, or a formula that changes it over time.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
}

/// Times are in seconds. The sustain level lasts until the note ends.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub attack: f64,
    pub decay: f64,
    pub sustain: f64,
    pub release: f64,
}

impl Envelope {
    fn held(&self, t: f64) -> f64 {
        let attack = self.attack.max(MIN_ATTACK);
        if t < attack {
            return t / attack;
        }
        let left = 1.0 - ((t - attack) / self.decay.max(MIN_RELEASE)).min(1.0);
        self.sustain + (1.0 - self.sustain) * left * left * left
    }

    /// `t` seconds into a note that is held for `gate` seconds.
    fn level(&self, t: f64, gate: f64) -> f64 {
        if t < gate {
            return self.held(t);
        }
        let left = (1.0 - (t - gate) / self.release.max(MIN_RELEASE)).max(0.0);
        self.held(gate) * left * left * left
    }

    /// Seconds until the note is silent.
    fn length(&self, gate: f64) -> f64 {
        let released = gate + self.release.max(MIN_RELEASE);
        if self.sustain > 0.0 {
            return released;
        }
        released.min(self.attack.max(MIN_ATTACK) + self.decay.max(MIN_RELEASE))
    }
}

struct Param {
    formula: Result<f64, Formula>,
    /// The largest size its value can have.
    limit: f64,
    path: String,
}

impl Param {
    fn new(value: &Value, limit: f64, path: String) -> Result<Self, ScoreError> {
        let formula = match value {
            Value::Number(number) => Ok(*number),
            Value::Text(text) => Err(Formula::parse(text).map_err(|e| e.at(&path))?),
        };
        let param = Self {
            formula,
            limit,
            path,
        };
        if matches!(param.formula, Ok(number) if number.is_nan() || number.abs() > limit) {
            let message = format!("{} must be from -{limit} to {limit}.", param.path);
            return Err(ScoreError::score(message, "Use a smaller number."));
        }
        Ok(param)
    }

    fn at(&self, vars: &Vars) -> Result<f64, ScoreError> {
        let formula = match &self.formula {
            Ok(number) => return Ok(*number),
            Err(formula) => formula,
        };
        let value = formula.value(vars).map_err(|e| e.at(&self.path))?;
        if value.abs() > self.limit {
            let problem = format!("gives {value:.4}, outside -{0} to {0},", self.limit);
            return Err(formula.fails(&problem, vars).at(&self.path));
        }
        Ok(value)
    }
}

enum Generator {
    Additive(Vec<Param>),
    Fm {
        ratio: f64,
        index: Param,
    },
    Resonator {
        modes: Vec<f64>,
        damping: f64,
    },
    Noise {
        filter: Filter,
        cutoff: Param,
        q: f64,
    },
}

/// A recipe that is ready to play.
pub struct Instrument {
    envelope: Envelope,
    pitch: Option<Param>,
    generator: Generator,
}

/// The note an instrument plays.
pub struct Voice<'a> {
    pub freq: f64,
    pub velocity: f64,
    /// Seconds it is held.
    pub gate: f64,
    /// Seconds from the start of the track.
    pub time: f64,
    pub tempo: &'a Tempo,
}

/// Fades a frequency out just below the highest one that digital sound can hold. Anything above
/// would come back as a false tone.
fn audible(freq: f64) -> f64 {
    ((NYQUIST - freq) / (0.1 * NYQUIST)).clamp(0.0, 1.0)
}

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

/// Moves in a straight line from `from` to `to` across a block.
#[inline(always)]
fn between(from: f64, to: f64, i: usize) -> f64 {
    from + (to - from) * (i as u32 as f64 / BLOCK as f64)
}

impl Instrument {
    pub fn new(name: &str, sound: &Sound) -> Result<Self, ScoreError> {
        let at = |field: &str| format!("sounds.{name}.{field}");
        let within = |field: &str, value: f64, min: f64, max: f64| {
            if (min..=max).contains(&value) {
                return Ok(());
            }
            let message = format!("{} must be from {min} to {max}.", at(field));
            Err(ScoreError::score(message, "Change the value."))
        };
        let envelope = sound.envelope;
        within("envelope.attack", envelope.attack, 0.0, 10.0)?;
        within("envelope.decay", envelope.decay, 0.0, 10.0)?;
        within("envelope.sustain", envelope.sustain, 0.0, 1.0)?;
        within("envelope.release", envelope.release, 0.0, 5.0)?;
        let generator = match &sound.kind {
            Kind::Additive { partials } => {
                within("partials", partials.len() as f64, 1.0, 32.0)?;
                let params = partials.iter().enumerate();
                let params =
                    params.map(|(i, v)| Param::new(v, 10.0, at(&format!("partials[{i}]"))));
                Generator::Additive(params.collect::<Result<_, _>>()?)
            }
            Kind::Fm { ratio, index } => {
                within("ratio", *ratio, 0.01, 32.0)?;
                Generator::Fm {
                    ratio: *ratio,
                    index: Param::new(index, 100.0, at("index"))?,
                }
            }
            Kind::Resonator { modes, decay } => {
                within("modes", modes.len() as f64, 1.0, 32.0)?;
                for (i, mode) in modes.iter().enumerate() {
                    within(&format!("modes[{i}]"), *mode, 0.1, 64.0)?;
                }
                within("decay", *decay, 0.01, 30.0)?;
                Generator::Resonator {
                    modes: modes.clone(),
                    damping: libm::log(1000.0) / decay,
                }
            }
            Kind::Noise { filter, cutoff, q } => {
                within("q", *q, 0.5, 50.0)?;
                Generator::Noise {
                    filter: *filter,
                    cutoff: Param::new(cutoff, f64::MAX, at("cutoff"))?,
                    q: *q,
                }
            }
        };
        let pitch = sound.pitch.as_ref();
        Ok(Self {
            envelope,
            pitch: pitch
                .map(|v| Param::new(v, 96.0, at("pitch")))
                .transpose()?,
            generator,
        })
    }

    /// How many samples a note lasts, with its release.
    pub fn frames(&self, gate: f64) -> usize {
        (self.envelope.length(gate) * RATE).round() as usize
    }

    /// Roughly how much work one sample takes, in sine waves.
    pub fn waves(&self) -> usize {
        match &self.generator {
            Generator::Additive(partials) => partials.len(),
            Generator::Resonator { modes, .. } => modes.len(),
            Generator::Fm { .. } | Generator::Noise { .. } => 2,
        }
    }

    /// How loud the envelope is, from 0 to 1, `t` seconds into a note.
    pub fn level(&self, t: f64, gate: f64) -> f64 {
        self.envelope.level(t, gate)
    }

    /// Adds a note to `out`, which begins with it. Formulas are worked out once per block, and
    /// their values move in a straight line in between.
    pub fn play(
        &self,
        voice: &Voice,
        gain: f64,
        random: &mut Random,
        out: &mut [f64],
    ) -> Result<(), ScoreError> {
        let last = out.len() as f64 / RATE;
        let vars = |t: f64| Vars {
            t: t.min(last),
            beat: voice.tempo.beat(voice.time + t.min(last)),
            freq: voice.freq,
            velocity: voice.velocity,
        };
        let frequency = |vars: &Vars| match &self.pitch {
            None => Ok(voice.freq),
            Some(pitch) => pitch
                .at(vars)
                .map(|semitones| voice.freq * libm::pow(2.0, semitones / 12.0)),
        };
        // The values a generator needs at one moment.
        let control = |vars: &Vars, freq: f64, values: &mut Vec<f64>| {
            values.clear();
            match &self.generator {
                Generator::Additive(partials) => {
                    for (i, partial) in partials.iter().enumerate() {
                        values.push(partial.at(vars)? * audible(freq * (i + 1) as f64));
                    }
                }
                Generator::Fm { ratio, index } => {
                    // The bend makes tones up to about freq · (1 + ratio · (index + 1)).
                    let highest = ((NYQUIST - freq) / (freq * ratio) - 1.0).max(0.0);
                    values.push(index.at(vars)?.clamp(-highest, highest) / TAU);
                    values.push(audible(freq));
                }
                Generator::Resonator { modes, .. } => {
                    values.extend(modes.iter().map(|mode| audible(freq * mode) / mode));
                }
                Generator::Noise { filter, cutoff, q } => {
                    let hz = cutoff.at(vars)?.clamp(20.0, 0.45 * RATE);
                    // Makes up for the sound the filter takes away.
                    let kept = match filter {
                        Filter::High => 1.0 - hz / NYQUIST,
                        Filter::Low => (PI / 2.0 * hz * q.max(1.0) / NYQUIST).min(1.0),
                        Filter::Band => (PI / 2.0 * hz / q / NYQUIST).min(1.0),
                    };
                    values.push(libm::tan(PI * hz / RATE));
                    values.push((1.0 / kept).sqrt().min(50.0));
                }
            }
            Ok::<_, ScoreError>(())
        };

        let mut phase = 0.0;
        let mut freq = frequency(&vars(0.0))?;
        let (mut now, mut next) = (Vec::new(), Vec::new());
        control(&vars(0.0), freq, &mut now)?;
        let mut springs = [0.0f64; 2];
        for (index, out) in out.chunks_mut(BLOCK).enumerate() {
            let offset = index * BLOCK;
            let t = offset as f64 / RATE;
            let later = vars((offset + BLOCK) as f64 / RATE);
            let next_freq = frequency(&later)?;
            control(&later, next_freq, &mut next)?;

            // The phase is the integral of the frequency, so a bend never clicks.
            let step = freq / RATE;
            let bend = (next_freq - freq) / RATE / (2 * BLOCK) as f64;
            let mut turns = [0.0f64; BLOCK];
            for (i, value) in turns.iter_mut().enumerate() {
                let i = i as u32 as f64;
                *value = phase + i * (step + bend * i);
            }
            let mut block = [0.0f64; BLOCK];
            match &self.generator {
                Generator::Additive(_) => {
                    for (n, (from, to)) in now.iter().zip(&next).enumerate() {
                        if *from == 0.0 && *to == 0.0 {
                            continue;
                        }
                        let ratio = (n + 1) as f64;
                        for (i, value) in block.iter_mut().enumerate() {
                            *value += sine(turns[i] * ratio) * between(*from, *to, i);
                        }
                    }
                }
                Generator::Fm { ratio, .. } => {
                    for (i, value) in block.iter_mut().enumerate() {
                        let bent = turns[i] + sine(turns[i] * ratio) * between(now[0], next[0], i);
                        *value = sine(bent) * between(now[1], next[1], i);
                    }
                }
                Generator::Resonator { modes, damping } => {
                    // y'' + 2γy' + (ω² + γ²)y = 0, hit at t = 0, moves as exp(-γt) · sin(ωt).
                    // Faster modes lose their energy faster.
                    for (n, mode) in modes.iter().enumerate() {
                        let mut level = libm::exp(-damping * mode * t);
                        let fall = libm::exp(-damping * mode / RATE);
                        for (i, value) in block.iter_mut().enumerate() {
                            *value += sine(turns[i] * mode) * level * between(now[n], next[n], i);
                            level *= fall;
                        }
                    }
                }
                Generator::Noise { filter, q, .. } => {
                    // A state-variable filter, solved with the trapezoid rule.
                    for (i, value) in block.iter_mut().enumerate() {
                        let input = random.unit() * 2.0 - 1.0;
                        let g = between(now[0], next[0], i);
                        let band =
                            (springs[0] + g * (input - springs[1])) / (1.0 + g * (g + 1.0 / q));
                        let low = springs[1] + g * band;
                        springs = [2.0 * band - springs[0], 2.0 * low - springs[1]];
                        let kept = match filter {
                            Filter::Low => low,
                            Filter::Band => band / q,
                            Filter::High => input - band / q - low,
                        };
                        *value = kept * between(now[1], next[1], i);
                    }
                }
            }
            for (i, (out, value)) in out.iter_mut().zip(&block).enumerate() {
                let level = self.envelope.level(t + i as f64 / RATE, voice.gate);
                *out += value * level * gain;
            }
            phase += BLOCK as f64 * (step + bend * BLOCK as f64);
            freq = next_freq;
            std::mem::swap(&mut now, &mut next);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::{Curve, TempoPoint};

    #[test]
    fn sine_is_accurate() {
        for i in -20_000..=20_000 {
            let turns = i as f64 / 997.0;
            let error = (sine(turns) - (turns * TAU).sin()).abs();
            assert!(error < 1e-8, "{turns}: {error}");
        }
    }

    const FLAT: &str = r#""envelope":{"attack":0,"decay":0,"sustain":1,"release":0}"#;

    fn try_play(recipe: &str, freq: f64, gate: f64) -> Result<Vec<f64>, ScoreError> {
        let sound: Sound = serde_json::from_str(&format!("{{{recipe}}}")).unwrap();
        let instrument = Instrument::new("x", &sound)?;
        let voice = Voice {
            freq,
            velocity: 0.8,
            gate,
            time: 0.0,
            tempo: &Tempo::new(&[TempoPoint {
                beat: 0.0,
                bpm: 120.0,
                curve: Curve::Step,
            }]),
        };
        let mut out = vec![0.0; instrument.frames(gate)];
        instrument.play(&voice, 1.0, &mut Random::new(1, "x"), &mut out)?;
        assert!(out.iter().all(|v| v.is_finite()));
        Ok(out)
    }
    fn play(recipe: &str, freq: f64, gate: f64) -> Vec<f64> {
        try_play(&format!("{recipe},{FLAT}"), freq, gate).unwrap()
    }

    /// The strength of one frequency, where 1 is a full sine wave.
    fn strength(sound: &[f64], freq: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in sound.iter().enumerate() {
            let window = 1.0 - (TAU * i as f64 / sound.len() as f64).cos();
            let phase = TAU * freq * i as f64 / RATE;
            re += v * window * phase.cos();
            im += v * window * phase.sin();
        }
        re.hypot(im) * 2.0 / sound.len() as f64
    }

    #[test]
    fn additive_plays_each_partial_at_its_strength() {
        let sound = play(
            r#""kind":"additive","partials":[1,"1/2",0,-0.25]"#,
            220.0,
            1.0,
        );
        for (freq, wanted) in [
            (220.0, 1.0),
            (440.0, 0.5),
            (660.0, 0.0),
            (880.0, 0.25),
            (330.0, 0.0),
        ] {
            assert!((strength(&sound, freq) - wanted).abs() < 0.01, "{freq}");
        }
    }

    #[test]
    fn leaves_out_partials_that_are_too_high() {
        // The third partial, 30 kHz, would come back as a false tone at 18 kHz.
        let sound = play(r#""kind":"additive","partials":[1,1,1]"#, 10_000.0, 0.5);
        assert!(strength(&sound, 18_000.0) < 1e-6);
        assert!(strength(&sound, 20_000.0) > 0.9);
        let bent = play(r#""kind":"fm","ratio":3.1,"index":40"#, 3000.0, 0.5);
        for freq in [600.0, 1300.0, 2100.0] {
            assert!(strength(&bent, freq) < 0.01, "{freq}");
        }
    }

    #[test]
    fn fm_follows_its_formula() {
        // With index 0 only the note is left. Its sidebands are strongest at the start.
        let sound = play(
            r#""kind":"fm","ratio":2,"index":"3 * exp(-8 * t)""#,
            440.0,
            2.0,
        );
        let (early, late) = (&sound[..12_000], &sound[72_000..84_000]);
        assert!(strength(early, 1320.0) > 0.2);
        assert!(strength(late, 1320.0) < 0.01);
        assert!((strength(late, 440.0) - 1.0).abs() < 0.01);
    }

    #[test]
    fn resonator_solves_the_damped_spring() {
        let (freq, decay) = (200.0, 0.8);
        let sound = play(
            &format!(r#""kind":"resonator","modes":[1],"decay":{decay}"#),
            freq,
            0.5,
        );
        let (omega, gamma) = (TAU * freq, 1000f64.ln() / decay);
        // Solve the same equation in small steps and compare.
        let force = |y: f64, v: f64| -2.0 * gamma * v - (omega * omega + gamma * gamma) * y;
        let (mut y, mut v) = (0.0, omega);
        let h = 1.0 / RATE / 4.0;
        for (i, sample) in sound[..20_000].iter().enumerate() {
            if i > 100 {
                assert!((sample - y).abs() < 1e-5, "sample {i}: {sample} and {y}");
            }
            for _ in 0..4 {
                let (k1, l1) = (v, force(y, v));
                let (k2, l2) = (v + h / 2.0 * l1, force(y + h / 2.0 * k1, v + h / 2.0 * l1));
                let (k3, l3) = (v + h / 2.0 * l2, force(y + h / 2.0 * k2, v + h / 2.0 * l2));
                let (k4, l4) = (v + h * l3, force(y + h * k3, v + h * l3));
                y += h / 6.0 * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
                v += h / 6.0 * (l1 + 2.0 * l2 + 2.0 * l3 + l4);
            }
        }
    }

    #[test]
    fn noise_keeps_to_its_filter() {
        let band = play(
            r#""kind":"noise","filter":"band","cutoff":"freq","q":20"#,
            1000.0,
            1.0,
        );
        let power = |sound: &[f64], around: f64| -> f64 {
            (-10..=10)
                .map(|i| strength(sound, around + 3.0 * i as f64).powi(2))
                .sum()
        };
        assert!(power(&band, 1000.0) > 30.0 * power(&band, 2000.0));
        assert!(power(&band, 1000.0) > 30.0 * power(&band, 500.0));
        let high = play(
            r#""kind":"noise","filter":"high","cutoff":8000,"q":0.7"#,
            1000.0,
            1.0,
        );
        assert!(power(&high, 12_000.0) > 100.0 * power(&high, 1000.0));
        let low = play(
            r#""kind":"noise","filter":"low","cutoff":300,"q":0.7"#,
            1000.0,
            1.0,
        );
        assert!(power(&low, 150.0) > 100.0 * power(&low, 5000.0));
        // The filter changes the color, not much of the loudness.
        for sound in [&band, &high, &low] {
            let rms = (sound.iter().map(|v| v * v).sum::<f64>() / sound.len() as f64).sqrt();
            assert!((0.3..1.0).contains(&rms), "{rms}");
        }
    }

    #[test]
    fn pitch_formula_moves_the_note() {
        let sound = play(r#""kind":"additive","partials":[1],"pitch":12"#, 220.0, 0.5);
        assert!(strength(&sound, 440.0) > 0.98);
        let slide = play(
            r#""kind":"additive","partials":[1],"pitch":"24 * exp(-20 * t)""#,
            100.0,
            1.5,
        );
        assert!(strength(&slide[48_000..], 100.0) > 0.95);
        let jump = slide
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max);
        assert!(jump < TAU * 400.0 / RATE * 1.05, "no clicks: {jump}");
    }

    #[test]
    fn envelope_holds_and_releases() {
        let e = Envelope {
            attack: 0.1,
            decay: 0.2,
            sustain: 0.5,
            release: 0.4,
        };
        assert_eq!(e.level(0.0, 1.0), 0.0);
        assert!((e.level(0.05, 1.0) - 0.5).abs() < 1e-12);
        assert!((e.level(0.1, 1.0) - 1.0).abs() < 1e-12);
        assert!((e.level(0.3, 1.0) - 0.5).abs() < 1e-12);
        assert!((e.level(1.0, 1.0) - 0.5).abs() < 1e-12);
        assert!(e.level(1.2, 1.0) < 0.25 && e.level(1.2, 1.0) > 0.0);
        assert!(e.level(1.4, 1.0) < 1e-12);
        assert!((e.length(1.0) - 1.4).abs() < 1e-12);
        // Let go during the attack: it falls from where it was, without a jump.
        assert!((e.level(0.05, 0.05) - 0.5).abs() < 1e-12);
        // A sound that fades by itself ends early.
        let pluck = Envelope { sustain: 0.0, ..e };
        assert!((pluck.length(9.0) - 0.3).abs() < 1e-12);
    }

    #[test]
    fn explains_bad_recipes() {
        let fails = |recipe: &str| try_play(&format!("{recipe},{FLAT}"), 440.0, 0.5).unwrap_err();
        let e = fails(r#""kind":"fm","ratio":2,"index":"1 / t""#);
        assert_eq!(
            (e.code, e.path.as_deref()),
            ("FORMULA_INVALID", Some("sounds.x.index"))
        );
        assert!(e.message.contains("divides by zero 0.000 s"));
        let e = fails(r#""kind":"additive","partials":[1,"40 * t"]"#);
        assert_eq!(e.path.as_deref(), Some("sounds.x.partials[1]"));
        assert!(e.message.contains("outside -10 to 10"), "{}", e.message);
        assert_eq!(
            fails(r#""kind":"additive","partials":[]"#).code,
            "SCORE_INVALID"
        );
        assert_eq!(
            fails(r#""kind":"additive","partials":[11]"#).code,
            "SCORE_INVALID"
        );
        assert_eq!(
            fails(r#""kind":"resonator","modes":[0],"decay":1"#).code,
            "SCORE_INVALID"
        );
        assert_eq!(
            fails(r#""kind":"fm","ratio":2,"index":"2 *""#).code,
            "FORMULA_INVALID"
        );
    }
}
