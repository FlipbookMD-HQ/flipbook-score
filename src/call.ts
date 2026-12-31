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

type CallName = "score_start" | "score_formulas" | "score_plan" | "score_audio" | "score_effects_start";

interface EngineExports
  extends
    Record<CallName, (input: number, length: number) => number>,
    Record<"score_effects" | "score_solo" | "score_step", (...pointersAndLengths: number[]) => number> {
  memory: WebAssembly.Memory;
  score_alloc(length: number): number;
  score_finish(render: number): number;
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
  const bytesOf = (samples: Float32Array) =>
    new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
  const json = (input: unknown) => give(new TextEncoder().encode(JSON.stringify(input)));
  return {
    call: (name: CallName, input: unknown) => read(engine[name](...json(input))),
    effects(input: unknown, samples: Float32Array, memory: Uint8Array) {
      return read(engine.score_effects(...json(input), ...give(bytesOf(samples)), ...give(memory)));
    },
    solo: (input: unknown, audio: Float32Array) =>
      read(engine.score_solo(...json(input), ...give(bytesOf(audio)))),
    /** Nothing is freed while a track is made, so every recording uses the same place. */
    place(bytes: number) {
      const at = engine.score_alloc(bytes);
      return (audio: Float32Array): [number, number] => {
        new Uint8Array(engine.memory.buffer, at, bytes).set(bytesOf(audio));
        return [at, audio.byteLength];
      };
    },
    step: (render: number, audio: [number, number]) => read(engine.score_step(render, ...audio)),
    finish: (render: number) => read(engine.score_finish(render)),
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

/** Plays a stretch of one part, or one note. `audio` is what the stretch needs of a recording. */
export const callSolo = (
  module: WebAssembly.Module,
  input: unknown,
  audio: Float32Array = new Float32Array(),
) => open(module).solo(input, audio);

/** Which samples of its recording a stretch of a part needs, and the sample of the track where it starts. */
export interface AudioRange {
  from: number;
  to: number;
  start: number;
}
export const audioRange = (
  module: WebAssembly.Module,
  input: { score: unknown; part: string; section: [number, number] },
) => call(module, "score_audio", input).answer as AudioRange;

/** Makes a track one part at a time, all in the same memory. */
export function startTrack(module: WebAssembly.Module, score: unknown, frames: number, hasAudio: boolean) {
  const engine = open(module);
  const render = engine.call("score_start", score).answer as number;
  const give = engine.place(hasAudio ? frames * 4 : 0);
  return {
    /** Adds the next part. Returns false when there is none left. */
    step: (audio?: Float32Array) => engine.step(render, audio ? give(audio) : [0, 0]).answer as boolean,
    finish: () => engine.finish(render),
  };
}

/** Checks how formulas are written. Returns a problem, or null, for each one. */
export function checkFormulas(module: WebAssembly.Module, formulas: string[]) {
  if (!formulas.length) return [];
  return call(module, "score_formulas", formulas).answer as (Pick<Issue, "message" | "hint"> | null)[];
}
