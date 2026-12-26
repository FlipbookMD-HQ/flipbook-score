import { readFile } from "node:fs/promises";
import { type Issue, ScoreError } from "./issues.js";
import type { Score } from "./score.js";

/** Times are in seconds. */
export interface Note {
  part: string;
  time: number;
  duration: number;
  /** MIDI note number; 69 is A4. */
  pitch: number;
  /** 0 to 1. */
  velocity: number;
}

/** `beats.json`. Times are seconds from the first audio sample. See schema/beats.schema.json. */
export interface TimingMap {
  version: 1;
  duration: number;
  /** The audio these times belong to. */
  audio: { file: string; sampleRate: number; sha256: string };
  /** `index` counts from the start of the track, and `beat` from the start of its bar. */
  beats: { index: number; time: number; bar: number; beat: number }[];
  /** Sorted by time. */
  notes: Note[];
  /** Values from 0 to 1, `rate` times a second. The mix and each part reach 1 at their loudest moment. */
  energy: { rate: number; mix: number[]; parts: Record<string, number[]> };
}

export interface Track {
  sampleRate: number;
  left: Float32Array;
  right: Float32Array;
  /** The timing map, before it is linked to an audio file. */
  timing: Omit<TimingMap, "audio">;
  /** A Standard MIDI File. */
  midi: Uint8Array;
  warnings: Issue[];
}

interface EngineExports {
  memory: WebAssembly.Memory;
  score_alloc(length: number): number;
  score_render(input: number, length: number): number;
  score_formulas(input: number, length: number): number;
}

const SAMPLE_RATE = 48_000;
let compiled: Promise<WebAssembly.Module> | undefined;

export function loadEngine(): Promise<WebAssembly.Module> {
  // Both dist/ and src/ sit beside wasm/.
  compiled ??= readFile(new URL("../wasm/engine.wasm", import.meta.url)).then((bytes) =>
    WebAssembly.compile(bytes),
  );
  return compiled;
}

/** Calls one engine function with JSON and returns its answer, with any audio. */
async function call(name: "score_render" | "score_formulas", input: unknown) {
  // The engine imports nothing: it cannot reach files, the network, the clock or random numbers.
  // Each call has its own instance, so no state is shared and its memory is freed afterwards.
  const instance = await WebAssembly.instantiate(await loadEngine(), {});
  const engine = instance.exports as unknown as EngineExports;
  const json = new TextEncoder().encode(JSON.stringify(input));
  const at = engine.score_alloc(json.length);
  new Uint8Array(engine.memory.buffer, at, json.length).set(json);
  const output = engine[name](at, json.length);

  // Read the memory only now: the call can grow it, which replaces the buffer.
  const { buffer } = engine.memory;
  const [status, text, size, left, right, frames, midi, midiSize] = new Uint32Array(buffer, output, 8);
  const answer: unknown = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, text, size)));
  if (status !== 0) throw new ScoreError([answer as Issue]);
  const samples = (from?: number) =>
    from ? new Float32Array(buffer, from, frames).slice() : new Float32Array();
  const bytes = midi ? new Uint8Array(buffer, midi, midiSize).slice() : new Uint8Array();
  return { answer, left: samples(left), right: samples(right), midi: bytes };
}

/** Checks how formulas are written. Returns a problem, or null, for each one. */
export async function checkFormulas(formulas: string[]) {
  if (!formulas.length) return [];
  return (await call("score_formulas", formulas)).answer as (Pick<Issue, "message" | "hint"> | null)[];
}

interface Answer {
  notes: Note[];
  /** How much a mix that was too loud was turned down, or 1. */
  gain: number;
  /** Parts with notes that still sounded at the end. */
  trimmed: string[];
  /** The beat where the track ends. */
  beats: number;
  beatTimes: number[];
  energy: TimingMap["energy"];
}

/** A millionth of a second is far shorter than one sample. */
const round = (seconds: number) => Math.round(seconds * 1e6) / 1e6;

/** Turns a score into stereo audio, a timing map and MIDI. Reads and writes no project files. */
export async function renderScore(score: Score, { signal }: { signal?: AbortSignal } = {}): Promise<Track> {
  signal?.throwIfAborted();
  const { answer, left, right, midi } = await call("score_render", score);
  const { notes, gain, trimmed, beats, beatTimes, energy } = answer as Answer;
  const warnings: Issue[] = [];
  if (gain < 1) {
    const message = `The mix was ${(-20 * Math.log10(gain)).toFixed(1)} dB too loud and was turned down.`;
    const hint = "It is not distorted. For more control, lower the gain of some parts.";
    warnings.push({ code: "LEVEL_REDUCED", message, hint });
  }
  const end = beats.toFixed(1).replace(/\.0$/, "");
  for (const { id, from, to = 0 } of score.parts) {
    if (Math.max(from, to) <= beats + 1e-6) continue;
    const message = `The part ${JSON.stringify(id)} runs past the end of the track, at beat ${end}.`;
    warnings.push({
      code: "NOTES_TRIMMED",
      message,
      hint: "Make the duration longer, or use smaller beats.",
    });
  }
  if (trimmed.length) {
    const names = trimmed.map((id) => JSON.stringify(id)).join(", ");
    const message = `Notes still sounded when the track ended and were faded out, in: ${names}.`;
    const hint = `To let them ring, stop these parts before beat ${end} with "to", or make the duration longer.`;
    warnings.push({ code: "NOTES_TRIMMED", message, hint });
  }
  const timing: Track["timing"] = {
    version: 1,
    duration: left.length / SAMPLE_RATE,
    beats: beatTimes.map((time, index) => ({
      index,
      time: round(time),
      bar: Math.floor(index / score.beatsPerBar),
      beat: index % score.beatsPerBar,
    })),
    notes: notes.map((note) => ({
      ...note,
      time: round(note.time),
      duration: round(note.duration),
      velocity: round(note.velocity),
    })),
    energy,
  };
  return { sampleRate: SAMPLE_RATE, left, right, timing, midi, warnings };
}
