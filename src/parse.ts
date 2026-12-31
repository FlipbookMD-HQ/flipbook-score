import { type FieldPath, FieldReader, type Fields, quote } from "./fields.js";
import { type Issue, ScoreError } from "./issues.js";
import { parseYaml } from "./yaml.js";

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

/** A number, or a formula that changes it over time, such as "4 * exp(-3 * t)". */
export type Value = number | string;

/** Times are in seconds. The sustain level, from 0 to 1, lasts until the note ends. */
export interface Envelope {
  attack: number;
  decay: number;
  sustain: number;
  release: number;
}

export const FILTERS = ["low", "band", "high"] as const;

export type Sound = {
  envelope: Envelope;
  /** Semitones added to the note. */
  pitch?: Value;
} & (
  | { kind: "additive"; partials: Value[] }
  | { kind: "fm"; ratio: number; index: Value }
  | { kind: "resonator"; modes: number[]; decay: number }
  | { kind: "noise"; filter: (typeof FILTERS)[number]; cutoff: Value; q: number }
);

/** A linear point is reached gradually from the point before it. */
export interface TempoPoint {
  beat: number;
  bpm: number;
  curve: "step" | "linear";
}

/** One stretch of beats where a part plays. */
export interface Block {
  from: number;
  to: number;
}

/** A recording that plays as a part. It keeps its own speed when the tempo changes. */
export interface PartAudio {
  /** A WAV file in the project. */
  src: string;
  /** The beat where it starts. */
  at: number;
  /** The piece of the file that plays, in seconds. Without `to`, it plays to the end of the file. */
  from: number;
  to?: number;
}

/** A note that was written by hand. Beats count from the start of the track. */
export interface WrittenNote {
  beat: number;
  /** MIDI note number. In the file, `note` has its name. */
  pitch: number;
  /** Beats until the key is released. */
  length: number;
  /** How hard it is played, from 0 to 1. */
  strength: number;
}

/** Changes the sound of a whole part. `bypass` keeps the settings, but changes nothing. */
export type Effect = { bypass?: boolean } & (
  | {
      kind: "filter";
      type: (typeof FILTERS)[number];
      /** Hz. */
      cutoff: number;
      q: number;
    }
  | {
      kind: "echo";
      /** Beats until the sound comes back. */
      time: number;
      /** How much of an echo comes back again. */
      feedback: number;
      /** From 0, only the sound itself, to 1, only the echo. */
      mix: number;
    }
  | {
      kind: "reverb";
      /** From 0, a small room, to 1, a cathedral. */
      size: number;
      mix: number;
    }
);

export interface Part {
  id: string;
  /** A name in `sounds`. */
  sound: string;
  rhythm: Rhythm;
  melody: Melody;
  /** The beats where the part starts and stops. Without `to`, it plays until the track ends. */
  from: number;
  to?: number;
  /** Volume; 1 changes nothing. */
  gain: number;
  /** From -1, left, to 1, right. */
  pan: number;
  /** Replaces the score's seed for this part. */
  seed?: number;
  /** Replaces the id when choosing random notes, so a renamed part or a copy keeps its music. */
  seedName?: string;
  /** The part is missing from the track. */
  mute?: boolean;
  /**
   * The part plays only in these, and starts its rules again in each one. `from` and `to` are then
   * the start of the first one and the end of the last one.
   */
  blocks?: Block[];
  /** At most 4, applied in order. */
  effects?: Effect[];
  /**
   * Hand-written notes, at most 4,000. They replace the rules and blocks, also when the list is
   * empty. The rules stay here to return to: without any in the file, they are `NO_RULES`.
   */
  notes?: WrittenNote[];
  /** Plays a recording instead of a sound with notes. The rules are then `NO_RULES`, and not used. */
  audio?: PartAudio;
}

/** A checked score with every default filled in. Pitches are MIDI note numbers. */
export interface Score {
  seed: number;
  /** Seconds. */
  duration: number;
  beatsPerBar: number;
  tempo: TempoPoint[];
  scale: { root: number; mode: Mode };
  sounds: Record<string, Sound>;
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

const SEED = { min: 0, max: 4_294_967_295, integer: true };
const PART_FIELDS = [
  ...["id", "sound", "rhythm", "melody", "from", "to", "blocks", "gain", "pan", "mute"],
  ...["seed", "seedName", "effects", "notes", "audio"],
];
const NOTE_HINT = "Use a note and octave, such as A2, C#4 or Bb3.";
const RHYTHMS = { euclidean: ["pulses", "steps", "rotate"], steps: ["pattern"] } as const;
const MELODIES = {
  markov: ["order", "octaves"],
  logistic: ["r", "octaves"],
  lsystem: ["axiom", "grammar", "iterations", "octaves"],
  notes: ["notes"],
} as const;

const keysOf = <T extends object>(value: T) => Object.keys(value) as (keyof T & string)[];

/** Reads the `rule` or `kind` first, because it decides which other fields are allowed. */
function readRule<T extends string>(
  value: unknown,
  at: FieldPath,
  rules: Record<T, readonly string[]>,
  shared: readonly string[],
  reader: FieldReader,
  key = "rule",
): { item: Fields; rule: T } | null {
  const names = keysOf(rules) as T[];
  const known = names.find((name) => name === (value as Fields | null | undefined)?.[key]);
  const own: readonly string[] = known ? rules[known] : (Object.values(rules) as string[][]).flat();
  const item = reader.object(value, at, [key, ...own, ...shared]);
  const rule = item && reader.choice(item, key, at, names, true);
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

const SOUNDS = {
  additive: ["partials"],
  fm: ["ratio", "index"],
  resonator: ["modes", "decay"],
  noise: ["filter", "cutoff", "q"],
} as const;
const NAME = /^[A-Za-z][\w-]*$/;
const NAME_HINT = "Start with a letter, then use letters, numbers, - or _.";

/** Parts without a sound use this plucked one, unless the score has its own "basic". */
const BASIC = "basic";
const BASIC_SOUND: Sound = {
  kind: "additive",
  partials: [1, 1 / 2, 1 / 3, 1 / 4, 1 / 5, 1 / 6],
  envelope: { attack: 0.005, decay: 1, sustain: 0, release: 0.03 },
};

interface Found {
  at: FieldPath;
  text: string;
}

/** Reads a number or a formula. The engine checks the formulas later, all together. */
function readValue(
  from: Fields,
  key: string | number,
  at: FieldPath,
  [min, max]: readonly [number, number],
  reader: FieldReader,
  formulas: Found[],
): Value | undefined {
  const value = from[key];
  if (typeof value === "number" && value >= min && value <= max) return value;
  if (typeof value === "string" && value.trim()) {
    formulas.push({ at: [...at, key], text: value });
    return value;
  }
  const hint = `Use a number from ${min} to ${max}, or a formula such as "exp(-3 * t)".`;
  const message =
    value == null ? `Missing value for ${quote(key)}.` : `${quote(value)} is not a valid value.`;
  reader.add([...at, key], message, hint);
  return undefined;
}

/** Reads a list with 1 to 32 items. */
function readList(from: Fields, key: string, at: FieldPath, example: string, reader: FieldReader): unknown[] {
  const values = reader.array(from, key, at);
  const isList = from[key] === undefined || Array.isArray(from[key]);
  if (isList && (values.length < 1 || values.length > 32)) {
    reader.add([...at, key], `${quote(key)} needs 1 to 32 values.`, `Use a list such as ${example}.`);
    return [];
  }
  return values;
}

function readEnvelope(from: Fields, at: FieldPath, reader: FieldReader): Envelope {
  const here = [...at, "envelope"];
  const fields = ["attack", "decay", "sustain", "release"];
  const item = from.envelope === undefined ? {} : (reader.object(from.envelope, here, fields) ?? {});
  return {
    attack: reader.number(item, "attack", here, { min: 0, max: 10 }) ?? 0.005,
    decay: reader.number(item, "decay", here, { min: 0, max: 10 }) ?? 0,
    sustain: reader.number(item, "sustain", here, { min: 0, max: 1 }) ?? 1,
    release: reader.number(item, "release", here, { min: 0, max: 5 }) ?? 0.05,
  };
}

function readSound(value: unknown, at: FieldPath, reader: FieldReader, formulas: Found[]): Sound | null {
  const found = readRule(value, at, SOUNDS, ["envelope", "pitch"], reader, "kind");
  if (!found) return null;
  const { item, rule: kind } = found;
  const read = (key: string, range: readonly [number, number]) =>
    readValue(item, key, at, range, reader, formulas) ?? 0;
  const shared = {
    envelope: readEnvelope(item, at, reader),
    ...(item.pitch === undefined ? {} : { pitch: read("pitch", [-96, 96]) }),
  };
  if (kind === "additive") {
    const values = readList(item, "partials", at, '[1, 1/2, "exp(-3 * t)"]', reader);
    const here = [...at, "partials"];
    const list = values as unknown as Fields;
    const partials = values.map((_, i) => readValue(list, i, here, [-10, 10], reader, formulas) ?? 0);
    return { ...shared, kind, partials };
  }
  if (kind === "fm") {
    const ratio = reader.number(item, "ratio", at, { min: 0.01, max: 32 }, true) ?? 1;
    return { ...shared, kind, ratio, index: read("index", [-100, 100]) };
  }
  if (kind === "resonator") {
    const modes = readList(item, "modes", at, "[1, 2.76, 5.4]", reader).map((mode, i) => {
      if (typeof mode === "number" && mode >= 0.1 && mode <= 64) return mode;
      const hint = "Use a number from 0.1 to 64: how many times faster than the note it moves.";
      reader.add([...at, "modes", i], `${quote(mode)} is not a valid mode.`, hint);
      return 1;
    });
    return {
      ...shared,
      kind,
      modes,
      decay: reader.number(item, "decay", at, { min: 0.01, max: 30 }, true) ?? 1,
    };
  }
  return {
    ...shared,
    kind,
    filter: reader.choice(item, "filter", at, FILTERS) ?? "band",
    cutoff: item.cutoff === undefined ? "freq" : read("cutoff", [20, 20_000]),
    q: reader.number(item, "q", at, { min: 0.5, max: 50 }) ?? 1,
  };
}

/** Returns a problem, or null, for each formula. */
export type FormulaCheck = (formulas: string[]) => (Pick<Issue, "message" | "hint"> | null)[];

/** Returns the sounds, and every name in the file, so a broken sound is not also reported as missing. */
function readSounds(from: Fields, reader: FieldReader, checkFormulas: FormulaCheck) {
  const sounds: Record<string, Sound> = { [BASIC]: BASIC_SOUND };
  const names = [BASIC];
  const formulas: Found[] = [];
  const all = from.sounds ?? {};
  if (typeof all !== "object" || Array.isArray(all)) {
    reader.add(["sounds"], "Expected a group of sounds.", "Give each sound a name, then its kind.");
    return { sounds, names };
  }
  const entries = Object.entries(all);
  if (entries.length > 32) reader.add(["sounds"], "The score has too many sounds.", "Use at most 32 sounds.");
  for (const [name, value] of entries.slice(0, 32)) {
    const at = ["sounds", name];
    names.push(name);
    if (!NAME.test(name) || name.length > 40) {
      reader.add(at, `${quote(name)} is not a valid name.`, NAME_HINT);
      continue;
    }
    const sound = readSound(value, at, reader, formulas);
    if (sound) sounds[name] = sound;
  }
  const problems = checkFormulas(formulas.map(({ text }) => text));
  for (const [i, problem] of problems.entries()) {
    if (problem) reader.add(formulas[i]!.at, problem.message, problem.hint, "FORMULA_INVALID");
  }
  return { sounds, names };
}

function readParts(score: Fields, sounds: readonly string[], reader: FieldReader): Part[] {
  const parts: Part[] = [];
  const values = reader.array(score, "parts", []);
  if (!values.length && (score.parts === undefined || Array.isArray(score.parts))) {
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
    const item = reader.object(value, at, PART_FIELDS);
    if (!item) continue;
    const id = reader.string(item, "id", at, 40, true);
    if (id && !NAME.test(id)) {
      reader.add([...at, "id"], `${quote(id)} is not a valid id.`, NAME_HINT);
    } else if (id && ids.has(id)) {
      reader.add([...at, "id"], `The id ${quote(id)} is used twice.`, "Give each part its own id.");
    }
    if (id) ids.add(id);
    const blocks = item.blocks == null ? [] : readBlocks(item, at, reader);
    const from = blocks[0]?.from ?? reader.number(item, "from", at, BEAT) ?? 0;
    const to = blocks.at(-1)?.to ?? reader.number(item, "to", at, { above: from, max: BEAT.max });
    const seed = reader.number(item, "seed", at, SEED);
    const seedName = reader.string(item, "seedName", at, 64);
    const mute = reader.boolean(item, "mute", at);
    const gain = reader.number(item, "gain", at, { min: 0, max: 4 }) ?? 1;
    const pan = reader.number(item, "pan", at, { min: -1, max: 1 }) ?? 0;
    const effects = item.effects == null ? [] : readEffects(item, at, reader);
    const sound = reader.choice(item, "sound", at, sounds) ?? BASIC;
    const audio = item.audio == null ? undefined : readAudio(item, at, reader);
    const notes = item.notes == null ? undefined : readNotes(item, at, reader);
    const { rhythm, melody } = {
      rhythm:
        (notes || audio) && item.rhythm == null
          ? { ...NO_RULES.rhythm }
          : readRhythm(item.rhythm, [...at, "rhythm"], reader),
      melody:
        (notes || audio) && item.melody == null
          ? { ...NO_RULES.melody }
          : readMelody(item.melody, [...at, "melody"], reader),
    };
    if (!id || !rhythm || !melody) continue;
    parts.push({
      ...{ id, sound, rhythm, melody, from, gain, pan },
      ...(to === undefined ? {} : { to }),
      ...(seed === undefined ? {} : { seed }),
      ...(seedName === undefined ? {} : { seedName }),
      ...(mute ? { mute } : {}),
      ...(blocks.length ? { blocks } : {}),
      ...(effects.length ? { effects } : {}),
      ...(notes ? { notes } : {}),
      ...(audio ? { audio } : {}),
    });
  }
  return parts;
}

/** What only a part with notes has. */
const NOTE_FIELDS = ["sound", "rhythm", "melody", "notes", "blocks", "from", "to"];

function readAudio(from: Fields, at: FieldPath, reader: FieldReader): PartAudio {
  for (const key of NOTE_FIELDS.filter((key) => from[key] != null)) {
    const message = `${quote(key)} cannot be used together with "audio".`;
    reader.add([...at, key], message, "Remove it, or give the recording a part of its own.");
  }
  const here = [...at, "audio"];
  const item = reader.object(from.audio, here, ["src", "at", "from", "to"]) ?? {};
  const src = reader.string(item, "src", here, 255, true);
  if (src && !/\.wav$/i.test(src)) {
    const hint = "Save it as WAV with 48,000 samples a second, then use a path such as assets/voice.wav.";
    reader.add([...here, "src"], `${quote(src)} is not a WAV file.`, hint);
  }
  const start = reader.number(item, "from", here, { min: 0, max: MAX_SECONDS }) ?? 0;
  const to = reader.number(item, "to", here, { above: start, max: MAX_SECONDS });
  return {
    src: src ?? "",
    at: reader.number(item, "at", here, BEAT, true) ?? 0,
    from: start,
    ...(to === undefined ? {} : { to }),
  };
}

const EFFECTS = {
  filter: ["type", "cutoff", "q"],
  echo: ["time", "feedback", "mix"],
  reverb: ["size", "mix"],
} as const;
export const MAX_EFFECTS = 4;

function readEffects(from: Fields, at: FieldPath, reader: FieldReader): Effect[] {
  const values = reader.array(from, "effects", at);
  const here = [...at, "effects"];
  if (values.length > MAX_EFFECTS) {
    reader.add(here, "The part has too many effects.", `Use at most ${MAX_EFFECTS} effects.`);
    return [];
  }
  const share = { min: 0, max: 1 };
  return values.flatMap((value, i): Effect[] => {
    const place = [...here, i];
    const found = readRule(value, place, EFFECTS, ["bypass"], reader, "kind");
    if (!found) return [];
    const { item, rule: kind } = found;
    const shared = reader.boolean(item, "bypass", place) ? { bypass: true } : {};
    if (kind === "filter") {
      const type = reader.choice(item, "type", place, FILTERS) ?? "low";
      const cutoff = reader.number(item, "cutoff", place, { min: 20, max: 20_000 }, true) ?? 20;
      const q = reader.number(item, "q", place, { min: 0.1, max: 20 }) ?? 0.7;
      return [{ kind, type, cutoff, q, ...shared }];
    }
    const mix = reader.number(item, "mix", place, share) ?? 0.3;
    if (kind === "reverb") {
      return [{ kind, size: reader.number(item, "size", place, share) ?? 0.5, mix, ...shared }];
    }
    const time = reader.number(item, "time", place, { min: 0.05, max: 4 }, true) ?? 1;
    const feedback = reader.number(item, "feedback", place, { min: 0, max: 0.9 }) ?? 0.4;
    return [{ kind, time, feedback, mix, ...shared }];
  });
}

export const MAX_WRITTEN = 4000;
/** The rules of a part that only has written notes. */
export const NO_RULES = {
  rhythm: { rule: "euclidean", pulses: 4, steps: 16, rotate: 0, step: 0.25, gate: 0.9, chance: 1 },
  melody: { rule: "markov", octave: 0, octaves: 2, order: 1 },
} as const satisfies Pick<Part, "rhythm" | "melody">;

function readNotes(from: Fields, at: FieldPath, reader: FieldReader): WrittenNote[] {
  const values = reader.array(from, "notes", at);
  const here = [...at, "notes"];
  if (values.length > MAX_WRITTEN) {
    reader.add(here, "The part has too many notes.", `Use at most ${MAX_WRITTEN} notes.`);
    return [];
  }
  return values.flatMap((value, i): WrittenNote[] => {
    const place = [...here, i];
    const item = reader.object(value, place, ["beat", "note", "length", "strength"]);
    if (!item) return [];
    const beat = reader.number(item, "beat", place, BEAT, true) ?? 0;
    const pitch = parseNote(item.note);
    if (pitch === null) {
      const message =
        item.note === undefined ? 'Missing field "note".' : `${quote(item.note)} is not a note.`;
      reader.add([...place, "note"], message, NOTE_HINT);
    }
    const length = reader.number(item, "length", place, { above: 0, max: BEAT.max }, true) ?? 1;
    const strength = reader.number(item, "strength", place, { min: 0, max: 1 }) ?? 0.8;
    return [{ beat, pitch: pitch ?? 0, length, strength }];
  });
}

const MAX_SECONDS = 300;
/** The last beat of the longest track at the fastest tempo. */
const BEAT = { min: 0, max: 1500 };

function readBlocks(from: Fields, at: FieldPath, reader: FieldReader): Block[] {
  const values = reader.array(from, "blocks", at);
  const here = [...at, "blocks"];
  if (Array.isArray(from.blocks) && !values.length) {
    reader.add(here, "The list of blocks is empty.", "Add blocks, such as [{ from: 0, to: 16 }].");
  } else if (values.length > 64) {
    reader.add(here, "The part has too many blocks.", "Use at most 64 blocks.");
    return [];
  }
  for (const key of ["from", "to"].filter((key) => from[key] != null)) {
    const hint = "Remove it, or remove the blocks.";
    reader.add([...at, key], `${quote(key)} cannot be used together with "blocks".`, hint);
  }
  const blocks: Block[] = [];
  for (const [i, value] of values.entries()) {
    const place = [...here, i];
    const item = reader.object(value, place, ["from", "to"]);
    const start = item && reader.number(item, "from", place, BEAT, true);
    if (!item || start == null) continue;
    const end = reader.number(item, "to", place, { above: start, max: BEAT.max }, true);
    const last = blocks.at(-1);
    if (last && start < last.to) {
      const message = "Blocks must be in order and cannot overlap.";
      reader.add([...place, "from"], message, `The block before this one ends at beat ${last.to}.`);
    }
    if (end !== undefined) blocks.push({ from: start, to: end });
  }
  return blocks;
}

function readTempo(from: Fields, reader: FieldReader): TempoPoint[] {
  const values = reader.array(from, "tempo", []);
  if (values.length > 64) reader.add(["tempo"], "The score has too many tempo changes.", "Use at most 64.");
  const points: TempoPoint[] = [];
  for (const [i, value] of values.slice(0, 64).entries()) {
    const at = ["tempo", i];
    const item = reader.object(value, at, ["beat", "bpm", "curve"]);
    if (!item) continue;
    const beat = reader.number(item, "beat", at, BEAT, i > 0) ?? 0;
    const bpm = reader.number(item, "bpm", at, { min: 20, max: 300 }, true) ?? 120;
    const curve = reader.choice(item, "curve", at, ["step", "linear"]) ?? "step";
    const last = points.at(-1);
    if (i === 0 && beat !== 0) {
      reader.add([...at, "beat"], "The first tempo must start at beat 0.", "Use: beat: 0");
    } else if (i === 0 && curve === "linear") {
      reader.add(
        [...at, "curve"],
        "The first tempo has nothing to change from.",
        "Put the curve on the next tempo.",
      );
    } else if (last && item.beat !== undefined && beat <= last.beat) {
      reader.add([...at, "beat"], "Tempo changes must be in order.", `Use a beat after ${last.beat}.`);
    }
    points.push({ beat, bpm, curve });
  }
  return points.length ? points : [{ beat: 0, bpm: 120, curve: "step" }];
}

/**
 * Reads and checks a score. It needs no files, so it works in a browser too. Throws `ScoreError`
 * with every mistake in the text.
 */
export function readScore(text: string, file: string, checkFormulas: FormulaCheck): Score {
  const { data, lineOf } = parseYaml(text, file, "SCORE_INVALID");
  const reader = new FieldReader("SCORE_INVALID", file, lineOf);
  const from = reader.object(
    data,
    [],
    ["version", "seed", "duration", "beatsPerBar", "scale", "tempo", "sounds", "parts"],
  );
  if (!from || !reader.version(from)) throw new ScoreError(reader.issues);

  const seed = reader.number(from, "seed", [], SEED, true) ?? 0;
  const duration = reader.number(from, "duration", [], { above: 0, max: MAX_SECONDS }, true) ?? 0;
  const beatsPerBar = reader.number(from, "beatsPerBar", [], { min: 1, max: 16, integer: true }) ?? 4;
  const scale = reader.object(from.scale, ["scale"], ["root", "mode"]);
  const scaleRoot = parseNote(scale?.root);
  if (scale && scaleRoot === null) {
    const message =
      scale.root === undefined ? 'Missing field "root".' : `${quote(scale.root)} is not a note.`;
    reader.add(["scale", "root"], message, NOTE_HINT);
  }
  const mode = (scale && reader.choice(scale, "mode", ["scale"], MODES, true)) ?? "minor";
  const { sounds, names } = readSounds(from, reader, checkFormulas);
  const score: Score = {
    seed,
    duration,
    beatsPerBar,
    tempo: readTempo(from, reader),
    scale: { root: scaleRoot ?? 0, mode },
    sounds,
    parts: readParts(from, names, reader),
  };
  if (reader.issues.length) throw new ScoreError(reader.issues);
  return score;
}
