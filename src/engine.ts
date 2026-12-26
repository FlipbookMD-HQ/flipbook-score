import { readFile } from "node:fs/promises";

export interface Note {
  /** Seconds from the start. */
  time: number;
  duration: number;
  /** MIDI note number; 69 is A4. */
  pitch: number;
  /** 0 to 1. */
  velocity: number;
  /** -1 is left, 1 is right. */
  pan?: number;
}

export interface EngineInput {
  duration: number;
  notes: Note[];
}

export interface Audio {
  sampleRate: number;
  left: Float32Array;
  right: Float32Array;
}

export class EngineError extends Error {
  override name = "EngineError";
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

/** Renders notes to stereo audio. Each call uses its own engine instance, so no state is shared. */
export async function renderNotes(input: EngineInput): Promise<Audio> {
  // The engine imports nothing: it cannot reach files, the network, the clock or random numbers.
  const instance = await WebAssembly.instantiate(await loadEngine(), {});
  const engine = instance.exports as unknown as EngineExports;
  const json = new TextEncoder().encode(JSON.stringify(input));
  const at = engine.score_alloc(json.length);
  new Uint8Array(engine.memory.buffer, at, json.length).set(json);
  const output = engine.score_render(at, json.length);

  // Read the memory only now: rendering can grow it, which replaces the buffer.
  const { buffer } = engine.memory;
  const [status, first = 0, second = 0, length = 0] = new Uint32Array(buffer, output, 4);
  if (status !== 0) throw new EngineError(new TextDecoder().decode(new Uint8Array(buffer, first, length)));
  const copy = (from: number) => new Float32Array(buffer, from, length).slice();
  return { sampleRate: SAMPLE_RATE, left: copy(first), right: copy(second) };
}
