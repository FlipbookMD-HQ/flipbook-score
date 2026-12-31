//! A Standard MIDI File, so the notes can be edited in other music tools.

use crate::score::{Curve, Note, Score};
use crate::tempo::Tempo;

const TICKS: f64 = 960.0;
/// MIDI tempos can only jump. A gradual change becomes at least this many jumps in each beat, and
/// more when it is fast, so each one is about 2% or less on average.
const JUMPS_PER_BEAT: f64 = 16.0;
const JUMP: f64 = 0.02;

type Event = (u32, Vec<u8>);

fn tick(beat: f64) -> u32 {
    (beat * TICKS).round() as u32
}

/// MIDI's numbers of varying length: seven bits in each byte, the largest first.
fn push_length(out: &mut Vec<u8>, value: u32) {
    for shift in [21, 14, 7] {
        if value >> shift > 0 {
            out.push((value >> shift) as u8 & 0x7f | 0x80);
        }
    }
    out.push(value as u8 & 0x7f);
}

fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut event = vec![0xff, kind];
    push_length(&mut event, data.len() as u32);
    event.extend(data);
    event
}

/// `events` must be in order.
fn push_track(file: &mut Vec<u8>, events: &[Event], end: u32) {
    let mut data = Vec::new();
    let mut now = 0;
    for (at, event) in events {
        push_length(&mut data, at - now);
        data.extend(event);
        now = *at;
    }
    push_length(&mut data, end.max(now) - now);
    data.extend(meta(0x2f, &[]));
    file.extend(b"MTrk");
    file.extend((data.len() as u32).to_be_bytes());
    file.extend(data);
}

/// Every jump makes up for the rounding before it, so the errors do not build up.
fn tempo_events(score: &Score, tempo: &Tempo, last: f64) -> Vec<Event> {
    let mut beats = Vec::new();
    for (i, point) in score.tempo.iter().enumerate() {
        beats.push(point.beat);
        if let Some(next) = score.tempo.get(i + 1).filter(|p| p.curve == Curve::Linear) {
            let length = next.beat - point.beat;
            let change = libm::log(next.bpm / point.bpm).abs();
            let steps = (length * JUMPS_PER_BEAT).max(change / JUMP).ceil();
            beats.extend((1..steps as usize).map(|n| point.beat + length * n as f64 / steps));
        }
    }
    let mut ticks: Vec<u32> = beats
        .iter()
        .filter(|b| **b < last)
        .map(|b| tick(*b))
        .collect();
    ticks.dedup();
    let mut events = Vec::new();
    let mut time = 0.0;
    for (i, at) in ticks.iter().enumerate() {
        let from = f64::from(*at) / TICKS;
        // After the last change, one beat is enough to measure the tempo.
        let to = ticks
            .get(i + 1)
            .map_or(from + 1.0, |t| f64::from(*t) / TICKS);
        let wanted = (tempo.time(to) - time) / (to - from) * 1e6;
        let microseconds = wanted.round().clamp(1.0, 16_777_215.0);
        time += microseconds / 1e6 * (to - from);
        let bytes = (microseconds as u32).to_be_bytes();
        events.push((*at, meta(0x51, &bytes[1..])));
    }
    events
}

/// The first track has the tempo. Then each part has its own.
pub fn write(score: &Score, tempo: &Tempo, notes: &[Note]) -> Vec<u8> {
    let last = tempo.beat(score.duration);
    let end = tick(last);
    let mut file = b"MThd\0\0\0\x06\0\x01".to_vec();
    file.extend((score.parts.len() as u16 + 1).to_be_bytes());
    file.extend((TICKS as u16).to_be_bytes());

    let mut events = vec![(0, meta(0x58, &[score.beats_per_bar as u8, 2, 24, 8]))];
    events.extend(tempo_events(score, tempo, last));
    push_track(&mut file, &events, end);

    for (i, part) in score.parts.iter().enumerate() {
        // Channel 10, number 9 here, only plays drum kits.
        let channel = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15][i % 15];
        let mut events = vec![(0, meta(0x03, part.id.as_bytes()))];
        let own: Vec<&Note> = notes.iter().filter(|note| note.part == part.id).collect();
        for (n, note) in own.iter().enumerate() {
            let on = tick(tempo.beat(note.time));
            let mut off = tick(tempo.beat(note.time + note.duration)).max(on + 1);
            if part.notes.is_some() {
                // MIDI cannot tell two notes with the same pitch apart, so the next one ends this one.
                let later = own[n + 1..].iter().filter(|next| next.pitch == note.pitch);
                let next = later.map(|next| tick(tempo.beat(next.time)));
                off = next.take(1).fold(off, u32::min).max(on + 1);
            }
            let velocity = (note.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
            events.push((on, vec![0x90 | channel, note.pitch as u8, velocity]));
            events.push((off, vec![0x80 | channel, note.pitch as u8, 0]));
        }
        // Rules play one note at a time, so theirs are already in order. Written notes can overlap.
        // A note that ends goes before one that starts at the same moment.
        if part.notes.is_some() {
            events[1..].sort_by_key(|(at, event)| (*at, event[0] & 0x10));
        }
        push_track(&mut file, &events, end);
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lengths_like_the_standard() {
        // Examples from the Standard MIDI File specification.
        for (value, bytes) in [
            (0x00, &[0x00][..]),
            (0x7f, &[0x7f]),
            (0x80, &[0x81, 0x00]),
            (0x2000, &[0xc0, 0x00]),
            (0x4000, &[0x81, 0x80, 0x00]),
            (0x0fff_ffff, &[0xff, 0xff, 0xff, 0x7f]),
        ] {
            let mut out = Vec::new();
            push_length(&mut out, value);
            assert_eq!(out, bytes);
        }
    }
}
