use crate::random::Random;
use crate::score::{Melody, MelodyRule, Scale};
use crate::ScoreError;
use std::collections::BTreeMap;

/// The range that sounds clear on normal speakers: C1 to C8.
const LOWEST: i32 = 24;
const HIGHEST: i32 = 108;
const MAX_SYMBOLS: usize = 20_000;

/// Moves a note by octaves until it is in range, so it keeps its name.
fn fit(mut pitch: i32) -> i32 {
    while pitch < LOWEST {
        pitch += 12;
    }
    while pitch > HIGHEST {
        pitch -= 12;
    }
    pitch
}

fn pitch(scale: &Scale, degree: usize, octave: i32) -> i32 {
    let intervals = scale.mode.intervals();
    let up = (degree / intervals.len()) as i32 + octave;
    fit(scale.root + 12 * up + intervals[degree % intervals.len()])
}

/// Makes `count` pitches.
pub fn pitches(
    melody: &Melody,
    scale: &Scale,
    count: usize,
    random: &mut Random,
) -> Result<Vec<i32>, ScoreError> {
    let size = scale.mode.intervals().len();
    // The degrees to choose from, ending on the root of the top octave.
    let range = |octaves: usize| size * octaves + 1;
    let degrees = match &melody.rule {
        MelodyRule::Notes { notes } => {
            let written = notes.iter().map(|n| fit(n + 12 * melody.octave));
            return Ok(written.cycle().take(count).collect());
        }
        MelodyRule::Markov { order, octaves } => {
            markov(range(*octaves), size, *order, count, random)
        }
        MelodyRule::Logistic { r, octaves } => logistic(range(*octaves), *r, count, random),
        MelodyRule::Lsystem {
            axiom,
            grammar,
            iterations,
            octaves,
        } => {
            let symbols = expand(axiom, grammar, *iterations)?;
            walk(&symbols, range(*octaves), count, random)
        }
    };
    Ok(degrees
        .into_iter()
        .map(|degree| pitch(scale, degree, melody.octave))
        .collect())
}

/// A Markov chain: the next note depends only on the last one (order 1) or the last two (order 2).
fn markov(range: usize, size: usize, order: u32, count: usize, random: &mut Random) -> Vec<usize> {
    // How likely a move is, by its distance in scale steps. Small moves sound like a melody.
    const MOVES: [f64; 8] = [0.6, 3.0, 2.0, 1.0, 0.6, 0.3, 0.1, 0.2];
    let mut now = random.below(range);
    let mut last_move = 0i32;
    let mut degrees = Vec::with_capacity(count);
    let mut weights = vec![0.0; range];
    for _ in 0..count {
        degrees.push(now);
        for (next, weight) in weights.iter_mut().enumerate() {
            let step = next as i32 - now as i32;
            let distance = step.unsigned_abs() as usize;
            *weight = MOVES.get(distance).copied().unwrap_or(0.0);
            if next % size == 0 {
                *weight *= 1.4; // Melodies like to come home.
            }
            if order == 2 && step * last_move < 0 && last_move.abs() > 2 {
                *weight *= 3.0; // Turn back after a jump.
            } else if order == 2 && step * last_move > 0 && last_move.abs() <= 2 {
                *weight *= 1.6; // Keep going after a small move.
            }
        }
        let total: f64 = weights.iter().sum();
        let mut left = random.unit() * total;
        let next = weights
            .iter()
            .position(|weight| {
                left -= weight;
                left < 0.0
            })
            .unwrap_or(now);
        last_move = next as i32 - now as i32;
        now = next;
    }
    degrees
}

/// The logistic map, x → r·x·(1 − x). It settles into cycles for lower r and is chaotic near 4.
fn logistic(range: usize, r: f64, count: usize, random: &mut Random) -> Vec<usize> {
    let mut x = 0.1 + 0.8 * random.unit();
    let mut next = || {
        x = r * x * (1.0 - x);
        x
    };
    for _ in 0..32 {
        next(); // Let it leave its starting point.
    }
    (0..count)
        .map(|_| ((next() * range as f64) as usize).min(range - 1))
        .collect()
}

/// Rewrites every symbol by the grammar, again and again. The result repeats itself at every scale.
fn expand(
    axiom: &str,
    grammar: &BTreeMap<char, String>,
    iterations: u32,
) -> Result<String, ScoreError> {
    let mut symbols = axiom.to_string();
    for _ in 0..iterations {
        let mut next = String::new();
        for symbol in symbols.chars() {
            match grammar.get(&symbol) {
                Some(text) => next.push_str(text),
                None => next.push(symbol),
            }
            if next.len() > MAX_SYMBOLS {
                return Err(ScoreError::score(
                    format!("The L-system grows past {MAX_SYMBOLS} symbols."),
                    "Use fewer iterations.",
                ));
            }
        }
        symbols = next;
    }
    if !symbols.contains(|c: char| c.is_ascii_alphabetic()) {
        return Err(ScoreError::score(
            "The L-system has no letters left to play.",
            "Keep a letter in the axiom or the grammar.",
        ));
    }
    Ok(symbols)
}

/// Letters play the current note; `+` and `-` move it. The seed chooses where to begin.
fn walk(symbols: &str, range: usize, count: usize, random: &mut Random) -> Vec<usize> {
    let symbols = symbols.as_bytes();
    let mut degree = random.below(range);
    let start = random.below(symbols.len());
    let mut degrees = Vec::with_capacity(count);
    for symbol in symbols.iter().cycle().skip(start) {
        if degrees.len() == count {
            break;
        }
        match symbol {
            b'+' => degree = (degree + 1) % range,
            b'-' => degree = (degree + range - 1) % range,
            _ => degrees.push(degree),
        }
    }
    degrees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_the_algae_system() {
        // Lindenmayer's first example: its lengths are Fibonacci numbers.
        let grammar = BTreeMap::from([('A', "AB".to_string()), ('B', "A".to_string())]);
        assert_eq!(expand("A", &grammar, 4).unwrap(), "ABAABABA");
        assert_eq!(expand("A", &grammar, 7).unwrap().len(), 34);
        let double = BTreeMap::from([('A', "AAAAAAAAAA".to_string())]);
        assert!(expand("A", &double, 12).unwrap_err().hint.contains("fewer"));
        assert!(expand("+", &double, 1).is_err());
    }

    #[test]
    fn logistic_settles_or_wanders() {
        let distinct = |r: f64| {
            let mut found = logistic(1000, r, 400, &mut Random::new(7, "x"));
            let mut late = found.split_off(300);
            late.sort_unstable();
            late.dedup();
            late.len()
        };
        assert_eq!(distinct(3.2), 2); // A known cycle of two values.
        assert!(distinct(3.99) > 50);
    }

    #[test]
    fn markov_prefers_small_moves_and_stays_in_range() {
        for order in [1, 2] {
            let degrees = markov(11, 5, order, 4000, &mut Random::new(3, "m"));
            assert!(degrees.iter().all(|d| *d < 11));
            let small = degrees
                .windows(2)
                .filter(|w| w[0].abs_diff(w[1]) <= 2)
                .count();
            assert!(small > 2600, "order {order}: {small}");
        }
    }

    #[test]
    fn moves_notes_by_octaves_into_range() {
        assert_eq!(fit(9), 33);
        assert_eq!(fit(127), 103);
        assert_eq!(fit(60), 60);
    }
}
