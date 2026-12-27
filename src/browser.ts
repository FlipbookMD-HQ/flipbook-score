// Reads and plays scores in a browser. Nothing here, or in what it imports, may use Node.
import { call, checkFormulas, type Note } from "./call.js";
import { type Issue, ScoreError } from "./issues.js";
import { readScore, type Score } from "./parse.js";

export type { Note } from "./call.js";
export type { Issue, IssueCode } from "./issues.js";
export {
  type Block,
  type Envelope,
  FILTERS,
  type Melody,
  type Mode,
  MODES,
  parseNote,
  type Part,
  type Rhythm,
  type Score,
  type Sound,
  type TempoPoint,
  type Value,
} from "./parse.js";

/** Samples per second of everything the engine plays. */
export const SAMPLE_RATE = 48_000;

/** Either a score, or everything that is wrong with it. */
export type Parsed = { score: Score; issues: [] } | { score: null; issues: Issue[] };

export interface Plan {
  notes: Note[];
  /** Seconds of every whole beat. */
  beatTimes: number[];
  /** The beat where the track ends. */
  endBeat: number;
}

/** The engine. Its calls take a while and block, so run them in a worker. */
export interface Engine {
  /** Reads a score file's text, with the same checks and messages as the command line. */
  parse(text: string, file?: string): Parsed;
  /** Notes and timing without sound. Throws `ScoreError` for a score that is too heavy to play. */
  plan(score: Score): Plan;
  /**
   * One part alone, in mono, before its volume and position. Throws `ScoreError` when, for
   * example, a formula divides by zero while a note plays.
   */
  renderPart(score: Score, id: string): Float32Array<ArrayBuffer>;
  /** One note, to try a sound. `duration` is the seconds until the key is released. */
  renderNote(
    score: Score,
    sound: string,
    note: { pitch: number; velocity: number; duration: number },
  ): Float32Array<ArrayBuffer>;
}

const parse = (text: string, file: string, check: Parameters<typeof readScore>[2]): Parsed => {
  try {
    return { score: readScore(text, file, check), issues: [] };
  } catch (error) {
    if (error instanceof ScoreError) return { score: null, issues: error.issues };
    throw error;
  }
};

/**
 * Reads a score file's text without the engine, so it is quick enough for the page itself. It
 * finds every mistake except those inside formulas, which `Engine.parse` finds.
 */
export const parseScore = (text: string, file = "score"): Parsed =>
  parse(text, file, (formulas) => formulas.map(() => null));

/** `wasm` is the content of `@flipbook-md/score/engine.wasm`. */
export async function createEngine(wasm: BufferSource): Promise<Engine> {
  const module = await WebAssembly.compile(wasm);
  return {
    parse: (text, file = "score") => parse(text, file, (formulas) => checkFormulas(module, formulas)),
    plan(score) {
      const answer = call(module, "score_plan", score).answer as {
        notes: Note[];
        beats: number;
        beatTimes: number[];
      };
      return { notes: answer.notes, beatTimes: answer.beatTimes, endBeat: answer.beats };
    },
    renderPart: (score, part) => call(module, "score_solo", { score, part }).left,
    renderNote: (score, sound, note) => call(module, "score_solo", { score, note: { sound, ...note } }).left,
  };
}

export { ScoreError };
