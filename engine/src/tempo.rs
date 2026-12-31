//! The one clock every part uses. The time of a beat is the integral of 60 / bpm from beat 0, solved
//! exactly, so no error builds up during a track.

use crate::score::{Curve, TempoPoint};

struct Segment {
    beat: f64,
    time: f64,
    bpm: f64,
    /// How much the bpm changes with each beat.
    slope: f64,
}

pub struct Tempo(Vec<Segment>);

impl Tempo {
    /// `points` must start at beat 0 and go up. A linear point is reached gradually from the one before.
    pub fn new(points: &[TempoPoint]) -> Self {
        let mut segments: Vec<Segment> = Vec::with_capacity(points.len());
        for (i, point) in points.iter().enumerate() {
            let time = segments.last().map_or(0.0, |last| last.time_at(point.beat));
            let slope = match points.get(i + 1) {
                Some(next) if next.curve == Curve::Linear => {
                    (next.bpm - point.bpm) / (next.beat - point.beat)
                }
                _ => 0.0,
            };
            segments.push(Segment {
                beat: point.beat,
                time,
                bpm: point.bpm,
                slope,
            });
        }
        Self(segments)
    }

    /// The lowest bpm of the track.
    pub fn slowest(&self) -> f64 {
        (self.0.iter()).fold(f64::MAX, |least, segment| least.min(segment.bpm))
    }

    fn find(&self, is_before: impl Fn(&Segment) -> bool) -> &Segment {
        &self.0[self.0.partition_point(is_before).max(1) - 1]
    }

    /// Seconds from the start of the track.
    pub fn time(&self, beat: f64) -> f64 {
        self.find(|segment| segment.beat <= beat).time_at(beat)
    }

    /// The opposite of `time`.
    pub fn beat(&self, time: f64) -> f64 {
        self.find(|segment| segment.time <= time).beat_at(time)
    }
}

impl Segment {
    fn time_at(&self, beat: f64) -> f64 {
        let beats = beat - self.beat;
        // ln(1 + x) / x stays exact for very small changes, and is 1 when nothing changes.
        let x = self.slope * beats / self.bpm;
        let bend = if x == 0.0 { 1.0 } else { libm::log1p(x) / x };
        self.time + 60.0 * beats / self.bpm * bend
    }

    fn beat_at(&self, time: f64) -> f64 {
        let minutes = (time - self.time) / 60.0;
        let x = self.slope * minutes;
        let bend = if x == 0.0 { 1.0 } else { libm::expm1(x) / x };
        self.beat + self.bpm * minutes * bend
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Curve::{Linear, Step};

    fn tempo(points: &[(f64, f64, Curve)]) -> Tempo {
        let points: Vec<TempoPoint> = points
            .iter()
            .map(|(beat, bpm, curve)| TempoPoint {
                beat: *beat,
                bpm: *bpm,
                curve: *curve,
            })
            .collect();
        Tempo::new(&points)
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-10, "{a} and {b}");
    }

    #[test]
    fn constant_and_step_tempos() {
        let one = tempo(&[(0.0, 120.0, Step)]);
        close(one.time(7.0), 3.5);
        let two = tempo(&[(0.0, 60.0, Step), (4.0, 120.0, Step)]);
        close(two.time(4.0), 4.0);
        close(two.time(6.0), 5.0);
        close(two.beat(5.0), 6.0);
    }

    #[test]
    fn linear_tempo_matches_the_known_solution() {
        // From 60 to 120 bpm over 8 beats: 60 · 8 / 60 · ln 2 seconds.
        let t = tempo(&[(0.0, 60.0, Step), (8.0, 120.0, Linear)]);
        close(t.time(8.0), 8.0 * 2f64.ln());
        close(t.time(10.0), 8.0 * 2f64.ln() + 1.0);
        // And matches adding up 60 / bpm in small steps.
        let n = 200_000;
        let sum: f64 = (0..n)
            .map(|i| 5.0 * (i as f64 + 0.5) / n as f64)
            .map(|beat| 60.0 / (60.0 + 7.5 * beat) * 5.0 / n as f64)
            .sum();
        assert!((t.time(5.0) - sum).abs() < 1e-9);
    }

    #[test]
    fn very_small_changes_stay_exact() {
        let steady = tempo(&[(0.0, 100.0, Step)]).time(200.0);
        let almost = tempo(&[(0.0, 100.0, Step), (200.0, 100.0 + 1e-10, Linear)]).time(200.0);
        assert!((steady - almost).abs() < 1e-9);
    }

    #[test]
    fn time_and_beat_undo_each_other() {
        let t = tempo(&[
            (0.0, 90.0, Step),
            (4.0, 180.0, Linear),
            (8.0, 40.0, Step),
            (20.0, 20.0, Linear),
        ]);
        for i in 0..400 {
            let beat = i as f64 * 0.07;
            close(t.beat(t.time(beat)), beat);
            assert!(t.time(beat + 0.07) > t.time(beat));
        }
    }
}
