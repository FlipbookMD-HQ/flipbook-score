import { promises as fs } from "node:fs";
import path from "node:path";
import { type FieldPath, FieldReader, type Fields, quote } from "./fields.js";
import { readYaml, relativeTo, resolveInside } from "./files.js";
import { errorCode, type Issue, ScoreError } from "./issues.js";

export const MODES = [
  "major",
  "minor",
  "harmonic_minor",
  "dorian",
  "phrygian",
  "lydian",
  "mixolydian",
  "major_pentatonic",
  "minor_pentatonic",
  "blues",
  "whole_tone",
  "chromatic",
] as const;
export type Mode = (typeof MODES)[number];

export type Rhythm = {
  /** Beats from one step to the next. */
  step: number;
  /** How much of the time until the next hit a note fills, up to 1. */
  gate: number;
  /** How likely each hit is to play, from 0 to 1. */
  chance: number;
} & (
  { rule: "euclidean"; pulses: number; steps: number; rotate: number } | { rule: "steps"; pattern: string }
);

export type Melody = {
  /** Octaves up or down from the scale's root. */
  octave: number;
} & (
  | { rule: "markov"; order: number; octaves: number }
  | { rule: "logistic"; r: number; octaves: number }
  | { rule: "lsystem"; axiom: string; grammar: Record<string, string>; iterations: number; octaves: number }
  | { rule: "notes"; notes: number[] }
);

export interface Part {
  id: string;
  rhythm: Rhythm;
  melody: Melody;
}

/** A checked score with every default filled in. Pitches are MIDI note numbers. */
export interface Score {
  seed: number;
  /** Seconds. */
  duration: number;
  beatsPerBar: number;
  bpm: number;
  scale: { root: number; mode: Mode };
  parts: Part[];
}

const NOTE = /^([A-G])([#b]?)(-?\d)$/;
const SEMITONES: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

/** "A4" is 69. Returns null for anything that is not a note from C-1 to G9. */
export function parseNote(value: unknown): number | null {
  const match = typeof value === "string" ? NOTE.exec(value) : null;
  if (!match) return null;
  const [, letter = "", accidental, octave] = match;
  const shift = accidental === "#" ? 1 : accidental === "b" ? -1 : 0;
  const pitch = 12 * (Number(octave) + 1) + SEMITONES[letter]! + shift;
  return pitch >= 0 && pitch <= 127 ? pitch : null;
}

const NOTE_HINT = "Use a note and octave, such as A2, C#4 or Bb3.";
const RHYTHMS = { euclidean: ["pulses", "steps", "rotate"], steps: ["pattern"] } as const;
const MELODIES = {
  markov: ["order", "octaves"],
  logistic: ["r", "octaves"],
  lsystem: ["axiom", "grammar", "iterations", "octaves"],
  notes: ["notes"],
} as const;

const keysOf = <T extends object>(value: T) => Object.keys(value) as (keyof T & string)[];

/** Reads the `rule` first, because it decides which other fields are allowed. */
function readRule<T extends string>(
  value: unknown,
  at: FieldPath,
  rules: Record<T, readonly string[]>,
  shared: readonly string[],
  reader: FieldReader,
): { item: Fields; rule: T } | null {
  const names = keysOf(rules) as T[];
  const known = names.find((name) => name === (value as Fields | null | undefined)?.rule);
  const own: readonly string[] = known ? rules[known] : (Object.values(rules) as string[][]).flat();
  const item = reader.object(value, at, ["rule", ...own, ...shared]);
  const rule = item && reader.choice(item, "rule", at, names, true);
  return item && rule ? { item, rule } : null;
}

function readRhythm(value: unknown, at: FieldPath, reader: FieldReader): Rhythm | null {
  const found = readRule(value, at, RHYTHMS, ["step", "gate", "chance"], reader);
  if (!found) return null;
  const { item, rule } = found;
  const shared = {
    step: reader.number(item, "step", at, { min: 0.0625, max: 16 }) ?? 0.25,
    gate: reader.number(item, "gate", at, { min: 0.05, max: 1 }) ?? 0.9,
    chance: reader.number(item, "chance", at, { min: 0, max: 1 }) ?? 1,
  };
  if (rule === "steps") {
    const pattern = reader.string(item, "pattern", at, 256, true);
    if (pattern === undefined) return null;
    if (!/^[xX.]+$/.test(pattern)) {
      const hint = "Use x to play, X to play louder and . to rest, such as x..x..x.";
      reader.add([...at, "pattern"], `${quote(pattern)} is not a pattern.`, hint);
      return null;
    }
    return { ...shared, rule, pattern };
  }
  const steps = reader.number(item, "steps", at, { min: 1, max: 64, integer: true }, true);
  const pulses = reader.number(item, "pulses", at, { min: 0, max: steps ?? 64, integer: true }, true);
  const rotate = reader.number(item, "rotate", at, { min: 0, max: 64, integer: true }) ?? 0;
  return steps === undefined || pulses === undefined ? null : { ...shared, rule, pulses, steps, rotate };
}

const SYMBOLS = /^[A-Za-z+-]+$/;

function readMelody(value: unknown, at: FieldPath, reader: FieldReader): Melody | null {
  const found = readRule(value, at, MELODIES, ["octave"], reader);
  if (!found) return null;
  const { item, rule } = found;
  const octave = reader.number(item, "octave", at, { min: -4, max: 4, integer: true }) ?? 0;
  if (rule === "notes") {
    const values = reader.array(item, "notes", at);
    if (!values.length && (item.notes === undefined || Array.isArray(item.notes))) {
      reader.add([...at, "notes"], "The list of notes is empty.", "Add notes, such as [A3, C4, E4].");
    } else if (values.length > 1000) {
      reader.add([...at, "notes"], "The list of notes is too long.", "Use at most 1000 notes.");
    }
    const notes = values.map((note, i) => {
      const pitch = parseNote(note);
      if (pitch === null) reader.add([...at, "notes", i], `${quote(note)} is not a note.`, NOTE_HINT);
      return pitch ?? 0;
    });
    return { rule, octave, notes };
  }
  const octaves = reader.number(item, "octaves", at, { min: 1, max: 4, integer: true }) ?? 2;
  if (rule === "markov") {
    return {
      rule,
      octave,
      octaves,
      order: reader.number(item, "order", at, { min: 1, max: 2, integer: true }) ?? 1,
    };
  }
  if (rule === "logistic") {
    return { rule, octave, octaves, r: reader.number(item, "r", at, { min: 3, max: 4 }) ?? 3.9 };
  }
  const iterations = reader.number(item, "iterations", at, { min: 0, max: 12, integer: true }) ?? 4;
  const symbols = (from: Fields, key: string, here: FieldPath) => {
    const text = reader.string(from, key, here, 200, true);
    if (text === undefined || SYMBOLS.test(text)) return text;
    reader.add(
      [...here, key],
      `${quote(text)} is not valid here.`,
      "Use letters to play, + to go up and - to go down.",
    );
    return undefined;
  };
  const axiom = symbols(item, "axiom", at);
  const grammar: Record<string, string> = {};
  const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"];
  if (item.grammar === undefined) {
    reader.add(
      [...at, "grammar"],
      'Missing field "grammar".',
      "Add what each letter becomes, such as { A: A+B, B: A- }.",
    );
  } else {
    const rules = reader.object(item.grammar, [...at, "grammar"], letters) ?? {};
    for (const letter of Object.keys(rules).filter((key) => letters.includes(key))) {
      grammar[letter] = symbols(rules, letter, [...at, "grammar"]) ?? "";
    }
  }
  return axiom === undefined ? null : { rule, octave, octaves, axiom, grammar, iterations };
}

function readParts(from: Fields, reader: FieldReader): Part[] {
  const parts: Part[] = [];
  const values = reader.array(from, "parts", []);
  if (!values.length && (from.parts === undefined || Array.isArray(from.parts))) {
    reader.add(
      ["parts"],
      "The score has no parts.",
      "Add at least one part with an id, a rhythm and a melody.",
    );
  } else if (values.length > 32) {
    reader.add(["parts"], "The score has too many parts.", "Use at most 32 parts.");
  }
  const ids = new Set<string>();
  for (const [i, value] of values.entries()) {
    const at = ["parts", i];
    const item = reader.object(value, at, ["id", "rhythm", "melody"]);
    if (!item) continue;
    const id = reader.string(item, "id", at, 40, true);
    if (id && !/^[A-Za-z][\w-]*$/.test(id)) {
      const hint = "Start with a letter, then use letters, numbers, - or _.";
      reader.add([...at, "id"], `${quote(id)} is not a valid id.`, hint);
    } else if (id && ids.has(id)) {
      reader.add([...at, "id"], `The id ${quote(id)} is used twice.`, "Give each part its own id.");
    }
    if (id) ids.add(id);
    const rhythm = readRhythm(item.rhythm, [...at, "rhythm"], reader);
    const melody = readMelody(item.melody, [...at, "melody"], reader);
    if (id && rhythm && melody) parts.push({ id, rhythm, melody });
  }
  return parts;
}

function readTempo(from: Fields, reader: FieldReader): number {
  const values = reader.array(from, "tempo", []);
  if (values.length > 1) {
    reader.add(["tempo", 1], "Tempo changes are not supported yet.", "Use one tempo that starts at beat 0.");
  }
  if (!values.length) return 120;
  const at = ["tempo", 0];
  const item = reader.object(values[0], at, ["beat", "bpm"]);
  if (!item) return 120;
  if (item.beat !== undefined && item.beat !== 0) {
    reader.add([...at, "beat"], "The first tempo must start at beat 0.", "Use: beat: 0");
  }
  return reader.number(item, "bpm", at, { min: 20, max: 300 }, true) ?? 120;
}

export interface LoadedScore {
  /** The project folder, or the score's own folder when there is no project. */
  root: string;
  /** The score file, relative to `root`. */
  file: string;
  score: Score;
  warnings: Issue[];
}

const PROJECT_FILE = "project.yml";
const isFile = async (file: string) => (await fs.stat(file).catch(() => null))?.isFile() ?? false;

/** Accepts a `.score.yml` file, or a project folder whose `project.yml` names one. */
async function locate(input: string): Promise<{ root: string; absolute: string }> {
  const invalid = (message: string, hint: string, at: { file?: string; path?: string } = {}) =>
    new ScoreError([{ code: "PROJECT_INVALID", message, hint, ...at }]);
  let absolute: string;
  try {
    absolute = await fs.realpath(path.resolve(input));
  } catch (error) {
    if (!["ENOENT", "ENOTDIR"].includes(errorCode(error) ?? "")) throw error;
    throw invalid(`${quote(input)} was not found.`, "Check the path.");
  }
  if (path.basename(absolute) === PROJECT_FILE) absolute = path.dirname(absolute);
  if (!(await fs.stat(absolute)).isDirectory()) {
    if (!absolute.endsWith(".score.yml")) {
      throw invalid(`${quote(input)} is not a score.`, "Use a project folder or a .score.yml file.");
    }
    for (let dir = path.dirname(absolute); dir !== path.dirname(dir); dir = path.dirname(dir)) {
      if (await isFile(path.join(dir, PROJECT_FILE))) return { root: dir, absolute };
    }
    return { root: path.dirname(absolute), absolute };
  }
  const add = "Add to project.yml: score: track.score.yml";
  if (!(await isFile(path.join(absolute, PROJECT_FILE)))) {
    throw invalid(`${quote(input)} has no ${PROJECT_FILE}.`, "Use the path of a .score.yml file.");
  }
  const { data, lineOf } = await readYaml(path.join(absolute, PROJECT_FILE), PROJECT_FILE, "PROJECT_INVALID");
  const score = (data as Fields | null)?.score;
  if (score == null) throw invalid("The project has no score.", add, { file: PROJECT_FILE, path: "score" });
  const reader = new FieldReader("PROJECT_INVALID", PROJECT_FILE, lineOf);
  if (typeof score !== "string" || !score.endsWith(".score.yml")) {
    reader.add(["score"], `${quote(score)} is not a score.`, "Use the path of a .score.yml file.");
    throw new ScoreError(reader.issues);
  }
  const missing = { code: "ASSET_MISSING", hint: "Check the file name." } as const;
  const found = await resolveInside(absolute, score, reader, ["score"], missing);
  if (!found) throw new ScoreError(reader.issues);
  return { root: absolute, absolute: found };
}

/** Reads and checks a score. Throws `ScoreError` with every mistake in the file. */
export async function loadScore(input: string): Promise<LoadedScore> {
  const { root, absolute } = await locate(input);
  const file = relativeTo(root, absolute);
  const { data, lineOf } = await readYaml(absolute, file, "SCORE_INVALID");
  const reader = new FieldReader("SCORE_INVALID", file, lineOf);
  const from = reader.object(
    data,
    [],
    ["version", "seed", "duration", "beatsPerBar", "scale", "tempo", "parts"],
  );
  if (!from || !reader.version(from)) throw new ScoreError(reader.issues);

  const seed = reader.number(from, "seed", [], { min: 0, max: 4_294_967_295, integer: true }, true) ?? 0;
  const duration = reader.number(from, "duration", [], { above: 0, max: 60 }, true) ?? 0;
  const beatsPerBar = reader.number(from, "beatsPerBar", [], { min: 1, max: 16, integer: true }) ?? 4;
  const scale = reader.object(from.scale, ["scale"], ["root", "mode"]);
  const scaleRoot = parseNote(scale?.root);
  if (scale && scaleRoot === null) {
    const message =
      scale.root === undefined ? 'Missing field "root".' : `${quote(scale.root)} is not a note.`;
    reader.add(["scale", "root"], message, NOTE_HINT);
  }
  const mode = (scale && reader.choice(scale, "mode", ["scale"], MODES, true)) ?? "minor";
  const score: Score = {
    seed,
    duration,
    beatsPerBar,
    bpm: readTempo(from, reader),
    scale: { root: scaleRoot ?? 0, mode },
    parts: readParts(from, reader),
  };
  if (reader.issues.length) throw new ScoreError(reader.issues);
  return { root, file, score, warnings: [] };
}
