use crate::score::{Note, Score, MAX_NOTES};
use crate::tempo::Tempo;
use crate::{melody, rhythm, ScoreError};

/// Turns every part's rules or written notes into notes, sorted by time.
pub fn notes(score: &Score, tempo: &Tempo) -> Result<Vec<Note>, ScoreError> {
    let last = tempo.beat(score.duration);
    let mut notes = Vec::new();
    let too_many = || {
        Err(ScoreError::score(
            format!("The score makes more than {MAX_NOTES} notes."),
            "Use fewer parts or longer steps.",
        ))
    };
    for part in &score.parts {
        if part.audio.is_some() {
            continue;
        }
        if let Some(written) = &part.notes {
            if notes.len() + written.len() > MAX_NOTES {
                return too_many();
            }
            for (index, note) in written.iter().enumerate() {
                // As with rules, a note exactly on the end is not heard.
                if note.beat >= last - 1e-9 {
                    continue;
                }
                let time = tempo.time(note.beat);
                let end = tempo.time(note.beat + note.length);
                notes.push(Note {
                    part: part.id.clone(),
                    time,
                    duration: end.min(score.duration) - time,
                    pitch: note.pitch,
                    velocity: note.strength,
                    index,
                    beat: note.beat,
                    length: note.length,
                });
            }
            continue;
        }
        for (from, to) in part.spans(last) {
            // New random numbers in every block, so equal blocks play the same phrase.
            let random = |purpose: &str| part.random(score.seed, purpose);
            let hits = rhythm::hits(&part.rhythm, from, to, &mut random("rhythm"));
            if notes.len() + hits.len() > MAX_NOTES {
                return too_many();
            }
            let pitches = melody::pitches(
                &part.melody,
                &score.scale,
                hits.len(),
                &mut random("melody"),
            )?;
            let mut feel = random("velocity");
            for (index, (hit, pitch)) in hits.iter().zip(pitches).enumerate() {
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
                let time = tempo.time(hit.beat);
                let length = hit.gap * part.rhythm.gate;
                let end = tempo.time(hit.beat + length);
                notes.push(Note {
                    part: part.id.clone(),
                    time,
                    duration: end.min(score.duration) - time,
                    pitch,
                    velocity: 0.55 + stress + accent + 0.08 * feel.unit(),
                    index,
                    beat: hit.beat,
                    length,
                });
            }
        }
    }
    notes.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(notes)
}
