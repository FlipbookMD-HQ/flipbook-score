import { promises as fs } from "node:fs";
import path from "node:path";
import { checkFormulas } from "./call.js";
import { loadEngine } from "./engine.js";
import { FieldReader, type Fields, quote } from "./fields.js";
import { readText, readYaml, relativeTo, resolveInside } from "./files.js";
import { errorCode, type Issue, ScoreError } from "./issues.js";
import { readScore, type Score } from "./parse.js";
import { audioIn, type AudioReader, checkRecordings } from "./recordings.js";
import { parseYaml } from "./yaml.js";

export interface LoadedScore {
  /** The project folder, or the score's own folder when there is no project. */
  root: string;
  /** The score file, relative to `root`. */
  file: string;
  score: Score;
  /** Reads the recordings that the score names. Give it to `renderScore`. */
  audio: AudioReader;
  warnings: Issue[];
}

export const PROJECT_FILE = "project.yml";
const isFile = async (file: string) => (await fs.stat(file).catch(() => null))?.isFile() ?? false;

/**
 * Finds the score to use: a `.score.yml` file, or the one named by a project folder's
 * `project.yml`. Both paths are absolute and without links; `root` is the project folder.
 */
export async function findScore(input: string): Promise<{ root: string; absolute: string }> {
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
  const { root, absolute } = await findScore(input);
  const file = relativeTo(root, absolute);
  const tooLarge = { message: "The file is too large.", hint: "Keep project files under 1 MB.", file };
  const text = await readText(absolute, () => new ScoreError([{ code: "SCORE_INVALID", ...tooLarge }]));
  const engine = await loadEngine();
  const score = readScore(text, file, (formulas) => checkFormulas(engine, formulas));
  if (score.parts.some((part) => part.audio)) {
    const reader = new FieldReader("SCORE_INVALID", file, parseYaml(text, file, "SCORE_INVALID").lineOf);
    await checkRecordings(root, score, reader);
    if (reader.issues.length) throw new ScoreError(reader.issues);
  }
  return { root, file, score, audio: audioIn(root), warnings: [] };
}
