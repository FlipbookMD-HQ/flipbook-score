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

type CallName = "score_start" | "score_formulas" | "score_plan" | "score_solo" | "score_effects_start";
type StepName = "score_step" | "score_finish";

interface EngineExports
  extends
    Record<CallName, (input: number, length: number) => number>,
    Record<StepName, (render: number) => number> {
  memory: WebAssembly.Memory;
  score_alloc(length: number): number;
  score_effects(...pointersAndLengths: number[]): number;
}

function open(module: WebAssembly.Module) {
  // The engine imports nothing: it cannot reach files, the network, the clock or random numbers.
  const engine = new WebAssembly.Instance(module, {}).exports as unknown as EngineExports;
  /** Reads an answer, with any audio. */
  const read = (output: number) => {
    // Read the memory only now: the call can grow it, which replaces the buffer.
    const { buffer } = engine.memory;
    const [status, text, size, left, right, frames, midi, midiSize] = new Uint32Array(buffer, output, 8);
    const answer: unknown = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, text, size)));
    if (status !== 0) throw new ScoreError([answer as Issue]);
    const samples = (from?: number) =>
      from ? new Float32Array(buffer, from, frames).slice() : new Float32Array();
    const bytes = midi ? new Uint8Array(buffer, midi, midiSize).slice() : new Uint8Array();
    return { answer, left: samples(left), right: samples(right), midi: bytes };
  };
  /** Copies bytes into the engine. Returns where they are, and how many. */
  const give = (bytes: Uint8Array): [number, number] => {
    const at = engine.score_alloc(bytes.length);
    new Uint8Array(engine.memory.buffer, at, bytes.length).set(bytes);
    return [at, bytes.length];
  };
  const json = (input: unknown) => give(new TextEncoder().encode(JSON.stringify(input)));
  return {
    call: (name: CallName, input: unknown) => read(engine[name](...json(input))),
    effects(input: unknown, samples: Float32Array, memory: Uint8Array) {
      const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
      return read(engine.score_effects(...json(input), ...give(bytes), ...give(memory)));
    },
    step: (name: StepName, render: number) => read(engine[name](render)),
  };
}

/** Calls one engine function with JSON. Each call has its own memory, which is freed afterwards. */
export const call = (module: WebAssembly.Module, name: Exclude<CallName, "score_start">, input: unknown) =>
  open(module).call(name, input);

/** Adds a part's effects to samples. What the next stretch needs is in `midi`. */
export const callEffects = (
  module: WebAssembly.Module,
  input: { score: unknown; part: string; from: number },
  samples: Float32Array,
  memory: Uint8Array,
) => open(module).effects(input, samples, memory);

/** Makes a track one part at a time, all in the same memory. */
export function startTrack(module: WebAssembly.Module, score: unknown) {
  const engine = open(module);
  const render = engine.call("score_start", score).answer as number;
  return {
    /** Adds the next part. Returns false when there is none left. */
    step: () => engine.step("score_step", render).answer as boolean,
    finish: () => engine.step("score_finish", render),
  };
}

/** Checks how formulas are written. Returns a problem, or null, for each one. */
export function checkFormulas(module: WebAssembly.Module, formulas: string[]) {
  if (!formulas.length) return [];
  return call(module, "score_formulas", formulas).answer as (Pick<Issue, "message" | "hint"> | null)[];
}
