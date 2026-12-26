use crate::random::Random;
use crate::score::{Rhythm, RhythmRule};

/// A moment when a part plays.
pub struct Hit {
    pub beat: f64,
    /// Beats until the part's next hit.
    pub gap: f64,
    pub accent: bool,
}

/// One cycle of a rhythm: `None` rests and `Some(true)` is an accent.
fn cycle(rule: &RhythmRule) -> Vec<Option<bool>> {
    match rule {
        // Spreads the pulses as evenly as whole steps allow.
        RhythmRule::Euclidean {
            pulses,
            steps,
            rotate,
        } => (0..*steps)
            .map(|i| {
                let from = (i + steps - rotate % steps) % steps;
                ((from * pulses) % steps < *pulses).then_some(false)
            })
            .collect(),
        RhythmRule::Steps { pattern } => pattern
            .chars()
            .map(|c| (c != '.').then_some(c == 'X'))
            .collect(),
    }
}

/// Repeats a rhythm between two beats. Its first step is on `from`.
pub fn hits(rhythm: &Rhythm, from: f64, to: f64, random: &mut Random) -> Vec<Hit> {
    let cycle = cycle(&rhythm.rule);
    let mut hits: Vec<Hit> = Vec::new();
    for (index, step) in cycle.iter().cycle().enumerate() {
        let beat = from + index as f64 * rhythm.step;
        // A hit exactly on the end belongs to what comes next, even after rounding.
        if beat >= to - 1e-9 {
            break;
        }
        let Some(accent) = *step else { continue };
        // Always take a number, so changing the chance does not move the other hits' numbers.
        if random.unit() < rhythm.chance {
            hits.push(Hit {
                beat,
                gap: to - beat,
                accent,
            });
        }
    }
    for i in 1..hits.len() {
        hits[i - 1].gap = hits[i].beat - hits[i - 1].beat;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(pulses: usize, steps: usize, rotate: usize) -> String {
        let rule = RhythmRule::Euclidean {
            pulses,
            steps,
            rotate,
        };
        cycle(&rule)
            .iter()
            .map(|s| if s.is_some() { 'x' } else { '.' })
            .collect()
    }

    #[test]
    fn euclidean_patterns() {
        assert_eq!(pattern(3, 8, 0), "x..x..x.");
        assert_eq!(pattern(4, 16, 0), "x...x...x...x...");
        assert_eq!(pattern(5, 8, 0), "x.x.xx.x");
        assert_eq!(pattern(0, 4, 0), "....");
        assert_eq!(pattern(4, 4, 0), "xxxx");
        assert_eq!(pattern(3, 8, 1), ".x..x..x");
        assert_eq!(pattern(3, 8, 9), pattern(3, 8, 1));
    }

    #[test]
    fn euclidean_hits_are_spread_evenly() {
        for steps in 1..=32 {
            for pulses in 1..=steps {
                let p = pattern(pulses, steps, 0);
                assert_eq!(p.matches('x').count(), pulses);
                let at: Vec<usize> = p.match_indices('x').map(|(i, _)| i).collect();
                let gaps: Vec<usize> = (0..pulses)
                    .map(|i| (at[(i + 1) % pulses] + steps - at[i] - 1) % steps + 1)
                    .collect();
                assert!(gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1);
            }
        }
    }

    #[test]
    fn repeats_and_measures_gaps() {
        let rhythm = Rhythm {
            step: 0.5,
            gate: 1.0,
            chance: 1.0,
            rule: RhythmRule::Steps {
                pattern: "x.X".into(),
            },
        };
        let hits = hits(&rhythm, 0.0, 3.0, &mut Random::new(1, "a"));
        let got: Vec<_> = hits.iter().map(|h| (h.beat, h.gap, h.accent)).collect();
        assert_eq!(
            got,
            [
                (0.0, 1.0, false),
                (1.0, 0.5, true),
                (1.5, 1.0, false),
                (2.5, 0.5, true)
            ]
        );
        let later = super::hits(&rhythm, 4.0, 5.2, &mut Random::new(1, "a"));
        assert_eq!(later.iter().map(|h| h.beat).collect::<Vec<_>>(), [4.0, 5.0]);
        assert!((later[1].gap - 0.2).abs() < 1e-12);
    }
}
