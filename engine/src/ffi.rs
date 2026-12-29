//! The WebAssembly boundary. The host makes a new instance for each render and then drops it, so
//! nothing here is freed: the whole memory goes away with the instance.

use crate::render::{instruments, Mixer};
use crate::tempo::Tempo;
use crate::{
    compose, plan, render_note, render_section, track, Formula, Note, Score, ScoreError, Trial,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// What every call returns: 32-bit values the host reads from memory.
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

/// A track that is being made. Like everything here, it lives as long as the instance.
pub struct Render {
    score: &'static Score,
    tempo: &'static Tempo,
    notes: &'static [Note],
    mixer: Option<Mixer<'static>>,
}

fn start(json: &[u8]) -> Result<Render, ScoreError> {
    let (score, notes) = compose(json)?;
    let score: &'static Score = Box::leak(Box::new(score));
    let tempo: &'static Tempo = Box::leak(Box::new(Tempo::new(&score.tempo)));
    let notes: &'static [Note] = notes.leak();
    let instruments = Box::leak(Box::new(instruments(score)?));
    Ok(Render {
        mixer: Some(Mixer::new(score, tempo, notes, instruments)?),
        score,
        tempo,
        notes,
    })
}

fn answer(result: Result<impl Serialize, ScoreError>) -> *const Output {
    Box::leak(Box::new(match result {
        Ok(data) => Output::new(0, &data),
        Err(error) => Output::new(1, &error),
    }))
}

/// Starts a track. The result is the number to give to `score_step` and `score_finish`.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_start(input: *const u8, length: usize) -> *const Output {
    let render = start(std::slice::from_raw_parts(input, length));
    answer(render.map(|render| std::ptr::from_mut(Box::leak(Box::new(render))) as usize))
}

/// Adds the next part. The result is false when there is none left.
///
/// # Safety
/// `render` must come from `score_start`.
#[no_mangle]
pub unsafe extern "C" fn score_step(render: *mut Render) -> *const Output {
    answer((*render).mixer.as_mut().map_or(Ok(false), Mixer::step))
}

/// The finished track. Call it once.
///
/// # Safety
/// `render` must come from `score_start`.
#[no_mangle]
pub unsafe extern "C" fn score_finish(render: *mut Render) -> *const Output {
    let Some(mixer) = (*render).mixer.take() else {
        return answer(Err::<(), _>(ScoreError::score(
            "The track is already finished.",
            "Start again.",
        )));
    };
    let Render {
        score,
        tempo,
        notes,
        ..
    } = *render;
    let track = track(score, tempo, notes.to_vec(), mixer.finish());
    Box::leak(Box::new(Output {
        length: track.audio.left.len() as u32,
        left: leak(track.audio.left),
        right: leak(track.audio.right),
        midi_length: track.midi.len() as u32,
        midi: leak(track.midi),
        ..Output::new(
            0,
            &serde_json::json!({ "notes": track.notes, "gain": track.audio.gain, "trimmed": track.audio.trimmed, "beats": track.beats, "beatTimes": track.beat_times, "energy": track.audio.energy }),
        )
    }))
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

/// What to play alone: a stretch of one part, or one note with a sound.
#[derive(Deserialize)]
struct Solo<'a> {
    #[serde(borrow)]
    score: &'a RawValue,
    part: Option<String>,
    /// The first frame, and the one after the last.
    #[serde(default)]
    section: [usize; 2],
    note: Option<Trial>,
}

fn solo(json: &[u8]) -> Result<Output, ScoreError> {
    let invalid = |what: String| ScoreError::score(what, "Give a score and a part or a note.");
    let request: Solo =
        serde_json::from_slice(json).map_err(|e| invalid(format!("Cannot read this: {e}.")))?;
    let score = request.score.get().as_bytes();
    let (samples, answer) = match (request.part, request.note) {
        (Some(id), None) => {
            let [from, to] = request.section;
            let section = render_section(score, &id, from..to)?;
            let answer = serde_json::json!({ "peak": section.peak, "power": section.power });
            (section.samples, answer)
        }
        (None, Some(note)) => (render_note(score, &note)?, serde_json::Value::Null),
        _ => return Err(invalid("There is nothing to play.".into())),
    };
    Ok(Output {
        length: samples.len() as u32,
        left: leak(samples),
        ..Output::new(0, &answer)
    })
}

/// Plays a stretch of one part, or one note, in mono. The samples are in `left`.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_solo(input: *const u8, length: usize) -> *const Output {
    let output = solo(std::slice::from_raw_parts(input, length));
    Box::leak(Box::new(
        output.unwrap_or_else(|error| Output::new(1, &error)),
    ))
}
