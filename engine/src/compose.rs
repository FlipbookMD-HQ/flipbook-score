use crate::random::Random;
use crate::score::{Note, Score, MAX_NOTES};
use crate::{melody, rhythm, ScoreError};

/// Turns every part's rules into notes, sorted by time.
pub fn notes(score: &Score) -> Result<Vec<Note>, ScoreError> {
    let seconds = 60.0 / score.bpm;
    let beats = score.duration / seconds;
    let mut notes = Vec::new();
    for part in &score.parts {
        let random = |purpose: &str| Random::new(score.seed, &format!("{}/{purpose}", part.id));
        let hits = rhythm::hits(&part.rhythm, beats, &mut random("rhythm"));
        if notes.len() + hits.len() > MAX_NOTES {
            return Err(ScoreError::score(
                format!("The score makes more than {MAX_NOTES} notes."),
                "Use fewer parts or longer steps.",
            ));
        }
        let pitches = melody::pitches(
            &part.melody,
            &score.scale,
            hits.len(),
            &mut random("melody"),
        )?;
        let mut feel = random("velocity");
        for (hit, pitch) in hits.iter().zip(pitches) {
            let is_on = |every: f64| {
                let past = hit.beat % every;
                past.min(every - past) < 1e-6
            };
            let stress = if is_on(score.beats_per_bar.into()) {
                0.15
            } else if is_on(1.0) {
                0.07
            } else {
                0.0
            };
            let accent = if hit.accent { 0.2 } else { 0.0 };
            let time = hit.beat * seconds;
            notes.push(Note {
                part: part.id.clone(),
                time,
                duration: (hit.gap * part.rhythm.gate * seconds).min(score.duration - time),
                pitch,
                velocity: 0.55 + stress + accent + 0.08 * feel.unit(),
            });
        }
    }
    notes.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(notes)
}
