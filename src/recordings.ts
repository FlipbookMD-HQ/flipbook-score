import { promises as fs } from "node:fs";
import path from "node:path";
import { type FieldPath, FieldReader } from "./fields.js";
import { resolveInside } from "./files.js";
import { ScoreError } from "./issues.js";
import type { Score } from "./parse.js";
import { MAX_AUDIO_BYTES, readWav, TOO_LARGE } from "./wav.js";

/** Gives the samples of a recording that a score names. */
export type AudioReader = (src: string) => Promise<Float32Array>;

/** Reads one recording of a project. Returns null after reporting a problem. */
async function read(root: string, src: string, reader: FieldReader, at: FieldPath) {
  const missing = { code: "ASSET_MISSING", hint: "Check the file name." } as const;
  const file = await resolveInside(root, src, reader, at, missing);
  if (!file) return null;
  const isLarge = (await fs.stat(file)).size > MAX_AUDIO_BYTES;
  const { samples, problem } = isLarge
    ? { samples: null, problem: TOO_LARGE }
    : readWav(await fs.readFile(file));
  if (problem) reader.add(at, problem.message, problem.hint, "AUDIO_INVALID");
  return samples;
}

/** Reads the recordings of a project folder, for `renderScore`. */
export function audioIn(root: string): AudioReader {
  return async (src) => {
    const reader = new FieldReader("SCORE_INVALID", src);
    const samples = await read(path.resolve(root), src, reader, []);
    if (!samples) throw new ScoreError(reader.issues);
    return samples;
  };
}

/** Reports every recording of a score that cannot be played. */
export async function checkRecordings(root: string, score: Score, reader: FieldReader) {
  const known = new Map<string, number | null>();
  for (const [p, { audio }] of score.parts.entries()) {
    if (!audio) continue;
    const at = ["parts", p, "audio"];
    if (!known.has(audio.src))
      known.set(audio.src, (await read(root, audio.src, reader, [...at, "src"]))?.length ?? null);
    const length = known.get(audio.src);
    if (length == null || audio.from * 48_000 < length) continue;
    const seconds = Math.floor((length / 48_000) * 100) / 100;
    reader.add([...at, "from"], `The recording is only ${seconds} seconds long.`, "Use an earlier start.");
  }
}
