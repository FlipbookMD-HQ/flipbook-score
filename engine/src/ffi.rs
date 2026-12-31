//! The WebAssembly boundary. The host makes a new instance for each render and then drops it, so
//! nothing here is freed: the whole memory goes away with the instance.

use crate::render::{instruments, Mixer};
use crate::tempo::Tempo;
use crate::{
    audio_range, compose, effects_start, plan, play_effects, render_note, render_section_with,
    track, Formula, Note, Score, ScoreError, Trial,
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
    /// The MIDI file, or what the effects still hold.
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

/// 32-bit samples from memory that has no alignment.
unsafe fn samples_at(audio: *const u8, length: usize) -> Vec<f32> {
    if length == 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(audio, length)
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .collect()
}

/// Adds the next part. The result is false when there is none left. `audio` has what the part needs
/// of its recording.
///
/// # Safety
/// `render` must come from `score_start`, and `audio` from `score_alloc` with at least `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn score_step(
    render: *mut Render,
    audio: *const u8,
    length: usize,
) -> *const Output {
    let audio = samples_at(audio, length);
    let mixer = (*render).mixer.as_mut();
    answer(mixer.map_or(Ok(false), |mixer| mixer.step(&audio)))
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
            &serde_json::json!({ "notes": track.notes, "gain": track.audio.gain, "trimmed": track.audio.trimmed, "ringing": track.audio.ringing, "beats": track.beats, "beatTimes": track.beat_times, "energy": track.audio.energy }),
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

/// A note of a plan also says where it is in beats, so it can be written down as it is.
#[derive(Serialize)]
struct Planned<'a> {
    #[serde(flatten)]
    note: &'a Note,
    beat: f64,
    length: f64,
}

/// Makes the notes and timing without any sound.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_plan(input: *const u8, length: usize) -> *const Output {
    let output = match plan(std::slice::from_raw_parts(input, length)) {
        Ok(plan) => {
            let notes: Vec<Planned> = (plan.notes.iter())
                .map(|note| Planned {
                    note,
                    beat: note.beat,
                    length: note.length,
                })
                .collect();
            Output::new(
                0,
                &serde_json::json!({ "notes": notes, "beats": plan.beats, "beatTimes": plan.beat_times }),
            )
        }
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

fn invalid(what: String) -> ScoreError {
    ScoreError::score(what, "Give a score and a part or a note.")
}

fn request(json: &[u8]) -> Result<Solo<'_>, ScoreError> {
    serde_json::from_slice(json).map_err(|e| invalid(format!("Cannot read this: {e}.")))
}

fn solo(json: &[u8], audio: &[f32]) -> Result<Output, ScoreError> {
    let request = request(json)?;
    let score = request.score.get().as_bytes();
    let (samples, answer) = match (request.part, request.note) {
        (Some(id), None) => {
            let [from, to] = request.section;
            let section = render_section_with(score, &id, from..to, audio)?;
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

/// The samples of its recording that a stretch of a part needs.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_audio(input: *const u8, length: usize) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    answer(request(json).and_then(|solo| {
        let id = solo.part.unwrap_or_default();
        let [from, to] = solo.section;
        audio_range(solo.score.get().as_bytes(), &id, from..to)
    }))
}

/// Plays a stretch of one part, or one note, in mono. The samples are in `left`. `audio` has what
/// the stretch needs of a recording.
///
/// # Safety
/// Both must come from `score_alloc` with their length in bytes.
#[no_mangle]
pub unsafe extern "C" fn score_solo(
    input: *const u8,
    length: usize,
    audio: *const u8,
    audio_length: usize,
) -> *const Output {
    let audio = samples_at(audio, audio_length);
    let output = solo(std::slice::from_raw_parts(input, length), &audio);
    Box::leak(Box::new(
        output.unwrap_or_else(|error| Output::new(1, &error)),
    ))
}

/// The effects of one part, from a frame on.
#[derive(Deserialize)]
struct Chain<'a> {
    #[serde(borrow)]
    score: &'a RawValue,
    part: String,
    from: usize,
}

fn chain(json: &[u8]) -> Result<Chain<'_>, ScoreError> {
    serde_json::from_slice(json).map_err(|e| {
        ScoreError::score(
            format!("Cannot read this: {e}."),
            "Give a score, a part and a frame.",
        )
    })
}

/// The latest frame from which the effects of a part can start and sound right at `from`.
///
/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_effects_start(input: *const u8, length: usize) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    answer(chain(json).and_then(|c| effects_start(c.score.get().as_bytes(), &c.part, c.from)))
}

/// Adds the effects of a part to 32-bit samples. The result has the new ones in `left`, and what the
/// next stretch needs as `memory` in `midi`.
///
/// # Safety
/// All three must come from `score_alloc` with their length in bytes.
#[no_mangle]
pub unsafe extern "C" fn score_effects(
    input: *const u8,
    length: usize,
    samples: *const u8,
    samples_length: usize,
    memory: *const u8,
    memory_length: usize,
) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    let samples = samples_at(samples, samples_length);
    let memory = std::slice::from_raw_parts(memory, memory_length);
    let played = chain(json)
        .and_then(|c| play_effects(c.score.get().as_bytes(), &c.part, c.from, &samples, memory));
    Box::leak(Box::new(match played {
        Ok((section, memory)) => Output {
            length: section.samples.len() as u32,
            left: leak(section.samples),
            midi_length: memory.len() as u32,
            midi: leak(memory),
            ..Output::new(
                0,
                &serde_json::json!({ "peak": section.peak, "power": section.power }),
            )
        },
        Err(error) => Output::new(1, &error),
    }))
}
