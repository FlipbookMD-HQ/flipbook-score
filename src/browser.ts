// Reads and plays scores in a browser. Nothing here, or in what it imports, may use Node.
import {
  type AudioRange,
  audioRange,
  call,
  callEffects,
  callSolo,
  checkFormulas,
  type Note,
} from "./call.js";
import { type Issue, ScoreError } from "./issues.js";
import { readScore, type Score } from "./parse.js";

export type { AudioRange, Note } from "./call.js";
export type { Issue, IssueCode } from "./issues.js";
export {
  type Block,
  type Effect,
  type Envelope,
  FILTERS,
  type Melody,
  type Mode,
  MAX_EFFECTS,
  MAX_WRITTEN,
  NO_RULES,
  MODES,
  parseNote,
  type Part,
  type PartAudio,
  type Rhythm,
  type Score,
  type Sound,
  type TempoPoint,
  type Value,
  type WrittenNote,
} from "./parse.js";

export {
  inspectWav,
  MAX_AUDIO_BYTES,
  MAX_AUDIO_SECONDS,
  readWav,
  type Recording,
  type WavInspection,
  type WavLayout,
} from "./wav.js";

/** Samples per second of everything the engine plays. */
export const SAMPLE_RATE = 48_000;

/** Either a score, or everything that is wrong with it. */
export type Parsed = { score: Score; issues: [] } | { score: null; issues: Issue[] };

/** A note with its place in beats, so that it can be written down as it is. */
export interface PlannedNote extends Note {
  beat: number;
  /** Beats until the key is released, also when the track ends before that. */
  length: number;
}

export interface Plan {
  notes: PlannedNote[];
  /** Seconds of every whole beat. */
  beatTimes: number[];
  /** The beat where the track ends. */
  endBeat: number;
}

/** A section starts at a multiple of this many samples, so that its `power` fits the track's. */
export const SECTION_STEP = SAMPLE_RATE / 60;

/** A stretch of one part alone, before its volume and position. */
export interface Section {
  /** Mono. Shorter than asked when the track ends first. */
  samples: Float32Array<ArrayBuffer>;
  /** The loudest moment. */
  peak: number;
  /**
   * How strong each `SECTION_STEP` is. Divided by the part's highest one in the whole track, this
   * is the energy in `beats.json`.
   */
  power: number[];
}

/** A section with the part's effects. */
export interface EffectSection extends Section {
  /** What the effects still hold. Give it back with the next section. */
  memory: Uint8Array;
}

/** The engine. Its calls take a while and block, so run them in a worker. */
export interface Engine {
  /** Reads a score file's text, with the same checks and messages as the command line. */
  parse(text: string, file?: string): Parsed;
  /** Notes and timing without sound. Throws `ScoreError` for a score that is too heavy to play. */
  plan(score: Score): Plan;
  /**
   * A stretch of one part, from the sample `from` up to `to`. It takes as long as its own length,
   * not the track's, and has the same samples as the whole part. With effects it takes longer, and is
   * the same within -90 dB. `from` must be a multiple of
   * `SECTION_STEP`. Throws `ScoreError` when, for example, a formula divides by zero while a note
   * plays. A part with a recording needs `audio`: the samples that `audioRange` names, or as many of
   * them as the file has.
   */
  renderSection(score: Score, id: string, from: number, to: number, audio?: Float32Array): Section;
  /** The samples of its recording that a section of a part needs. */
  audioRange(score: Score, id: string, from: number, to: number): AudioRange;
  /**
   * The latest sample from which a part's effects can start and still sound right at `from`. It is
   * `from` itself for a part without effects.
   */
  effectsStart(score: Score, id: string, from: number): number;
  /**
   * Adds a part's effects to its own sound, which was made without them and starts at the sample
   * `from`. With the `memory` of the section before it, the result has the same samples as the
   * whole part. So a changed effect does not need the part's own sound again.
   */
  renderEffects(
    score: Score,
    id: string,
    from: number,
    samples: Float32Array,
    memory?: Uint8Array,
  ): EffectSection;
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
        notes: PlannedNote[];
        beats: number;
        beatTimes: number[];
      };
      return { notes: answer.notes, beatTimes: answer.beatTimes, endBeat: answer.beats };
    },
    renderSection(score, part, from, to, audio) {
      if (!audio && score.parts.some(({ id, audio }) => id === part && audio))
        throw new TypeError("A part with a recording needs its samples.");
      const { answer, left } = callSolo(module, { score, part, section: [from, to] }, audio);
      return { samples: left, ...(answer as Pick<Section, "peak" | "power">) };
    },
    audioRange: (score, part, from, to) => audioRange(module, { score, part, section: [from, to] }),
    effectsStart: (score, part, from) =>
      call(module, "score_effects_start", { score, part, from }).answer as number,
    renderEffects(score, part, from, samples, memory = new Uint8Array()) {
      const { answer, left, midi } = callEffects(module, { score, part, from }, samples, memory);
      return { samples: left, memory: midi, ...(answer as Pick<Section, "peak" | "power">) };
    },
    renderNote: (score, sound, note) => callSolo(module, { score, note: { sound, ...note } }).left,
  };
}

export { ScoreError };
