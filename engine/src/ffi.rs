//! The WebAssembly boundary. The host makes a new instance for each render and then drops it, so
//! nothing here is freed: the whole memory goes away with the instance.

use crate::{plan, render, render_note, render_part, Formula, ScoreError, Trial};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// What `score_render` returns: 32-bit values the host reads from memory.
#[repr(C)]
pub struct Output {
    /// 0 is a result, 1 is an error. `text` is JSON and explains either one.
    status: u32,
    text: *const u8,
    text_length: u32,
    left: *const f32,
    right: *const f32,
    /// Frames per channel.
    length: u32,
    midi: *const u8,
    midi_length: u32,
}

impl Output {
    fn new(status: u32, data: &impl Serialize) -> Self {
        let text = serde_json::to_vec(data).unwrap_or_default();
        Self {
            status,
            text_length: text.len() as u32,
            text: leak(text),
            left: std::ptr::null(),
            right: std::ptr::null(),
            length: 0,
            midi: std::ptr::null(),
            midi_length: 0,
        }
    }
}

fn leak<T>(data: Vec<T>) -> *const T {
    data.leak().as_ptr()
}

/// Reserves zeroed memory for the input.
#[no_mangle]
pub extern "C" fn score_alloc(length: usize) -> *mut u8 {
    vec![0u8; length].leak().as_mut_ptr()
}

/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_render(input: *const u8, length: usize) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    let output = match render(json) {
        Ok(track) => Output {
            length: track.audio.left.len() as u32,
            left: leak(track.audio.left),
            right: leak(track.audio.right),
            midi_length: track.midi.len() as u32,
            midi: leak(track.midi),
            ..Output::new(
                0,
                &serde_json::json!({ "notes": track.notes, "gain": track.audio.gain, "trimmed": track.audio.trimmed, "beats": track.beats, "beatTimes": track.beat_times, "energy": track.audio.energy }),
            )
        },
        Err(error) => Output::new(1, &error),
    };
    Box::leak(Box::new(output))
}

/// Reads a JSON list of formulas. The result has an error, or null, for each one.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_formulas(input: *const u8, length: usize) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    let formulas: Vec<String> = serde_json::from_slice(json).unwrap_or_default();
    let errors: Vec<Option<ScoreError>> = formulas
        .iter()
        .map(|text| Formula::parse(text).err())
        .collect();
    Box::leak(Box::new(Output::new(0, &errors)))
}

/// Makes the notes and timing without any sound.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_plan(input: *const u8, length: usize) -> *const Output {
    let output = match plan(std::slice::from_raw_parts(input, length)) {
        Ok(plan) => Output::new(
            0,
            &serde_json::json!({ "notes": plan.notes, "beats": plan.beats, "beatTimes": plan.beat_times }),
        ),
        Err(error) => Output::new(1, &error),
    };
    Box::leak(Box::new(output))
}

/// What to play alone: one part, or one note with a sound.
#[derive(Deserialize)]
struct Solo<'a> {
    #[serde(borrow)]
    score: &'a RawValue,
    part: Option<String>,
    note: Option<Trial>,
}

fn solo(json: &[u8]) -> Result<Vec<f32>, ScoreError> {
    let invalid = |what: String| ScoreError::score(what, "Give a score and a part or a note.");
    let request: Solo =
        serde_json::from_slice(json).map_err(|e| invalid(format!("Cannot read this: {e}.")))?;
    let score = request.score.get().as_bytes();
    match (request.part, request.note) {
        (Some(id), None) => render_part(score, &id),
        (None, Some(note)) => render_note(score, &note),
        _ => Err(invalid("There is nothing to play.".into())),
    }
}

/// Plays one part or one note, in mono. The samples are in `left`.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_solo(input: *const u8, length: usize) -> *const Output {
    let output = match solo(std::slice::from_raw_parts(input, length)) {
        Ok(samples) => Output {
            length: samples.len() as u32,
            left: leak(samples),
            ..Output::new(0, &())
        },
        Err(error) => Output::new(1, &error),
    };
    Box::leak(Box::new(output))
}
