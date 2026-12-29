import { type Issue, ScoreError } from "./issues.js";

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

type EngineFunction = "score_render" | "score_formulas" | "score_plan" | "score_solo";

interface EngineExports extends Record<EngineFunction, (input: number, length: number) => number> {
  memory: WebAssembly.Memory;
  score_alloc(length: number): number;
}

/** Calls one engine function with JSON and returns its answer, with any audio. */
export function call(module: WebAssembly.Module, name: EngineFunction, input: unknown) {
  // The engine imports nothing: it cannot reach files, the network, the clock or random numbers.
  // Each call has its own instance, so no state is shared and its memory is freed afterwards.
  const instance = new WebAssembly.Instance(module, {});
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
export function checkFormulas(module: WebAssembly.Module, formulas: string[]) {
  if (!formulas.length) return [];
  return call(module, "score_formulas", formulas).answer as (Pick<Issue, "message" | "hint"> | null)[];
}
