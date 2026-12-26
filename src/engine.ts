import { readFile } from "node:fs/promises";
import { ScoreError } from "./issues.js";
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

export interface Track {
  sampleRate: number;
  left: Float32Array;
  right: Float32Array;
  /** Sorted by time. */
  notes: Note[];
}

interface EngineExports {
  memory: WebAssembly.Memory;
  score_alloc(length: number): number;
  score_render(input: number, length: number): number;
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

/** Turns a score into notes and stereo audio. Reads and writes no project files. */
export async function renderScore(score: Score, { signal }: { signal?: AbortSignal } = {}): Promise<Track> {
  signal?.throwIfAborted();
  // The engine imports nothing: it cannot reach files, the network, the clock or random numbers.
  // Each render has its own instance, so no state is shared and its memory is freed afterwards.
  const instance = await WebAssembly.instantiate(await loadEngine(), {});
  const engine = instance.exports as unknown as EngineExports;
  const json = new TextEncoder().encode(JSON.stringify(score));
  const at = engine.score_alloc(json.length);
  new Uint8Array(engine.memory.buffer, at, json.length).set(json);
  const output = engine.score_render(at, json.length);

  // Read the memory only now: rendering can grow it, which replaces the buffer.
  const { buffer } = engine.memory;
  const [status, first = 0, second = 0, length = 0, notes = 0, notesLength = 0] = new Uint32Array(
    buffer,
    output,
    6,
  );
  const text = (from: number, size: number) => new TextDecoder().decode(new Uint8Array(buffer, from, size));
  if (status !== 0) {
    const hint = "Check the score with: flipbook score check.";
    throw new ScoreError([{ code: "SCORE_INVALID", message: `${text(first, length)}.`, hint }]);
  }
  const samples = (from: number) => new Float32Array(buffer, from, length).slice();
  return {
    sampleRate: SAMPLE_RATE,
    left: samples(first),
    right: samples(second),
    notes: JSON.parse(text(notes, notesLength)) as Note[],
  };
}
