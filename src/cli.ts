import path from "node:path";
import { parseArgs, type ParseArgsConfig } from "node:util";
import { createSong } from "./create.js";
import { renderScore } from "./engine.js";
import { formatIssue, type Issue, ScoreError } from "./issues.js";
import { loadScore } from "./score.js";
import { writeTrack } from "./write.js";

const HELP = `Flipbook Score

Usage:
  flipbook score new <folder> [--title <text>] [--json]
  flipbook score check [path] [--json]
  flipbook score export [path] [--output <dir>] [--json]

new creates a song that already plays, in a new or empty folder.

path is a .score.yml file, or a project folder whose project.yml names one. It defaults to the
current folder. export writes track.wav, track.mid and beats.json to the project's build folder.`;

export interface Output {
  out(text: string): void;
  err(text: string): void;
}

interface Result {
  files: string[];
  warnings: Issue[];
  /** What to tell a person. */
  text: string;
}

const usage = (message: string) =>
  new ScoreError([{ code: "USAGE_INVALID", message, hint: "Run: flipbook score --help" }]);

function parse(args: string[], options: ParseArgsConfig["options"], fallback = ".") {
  try {
    const { values, positionals } = parseArgs({ args, options, allowPositionals: true });
    if (positionals.length > 1) throw new Error("Give one path at a time.");
    return { values: values as Record<string, unknown>, input: positionals[0] ?? fallback };
  } catch (error) {
    throw usage((error as Error).message.split(/\.\s/)[0]!.replace(/\.?$/, "."));
  }
}

async function create(args: string[]): Promise<Result> {
  const { input, values } = parse(args, { json: { type: "boolean" }, title: { type: "string" } }, "");
  if (!input) throw usage("Give a folder for the new song.");
  const { files } = await createSong(input, { title: values.title as string | undefined });
  const shown = files.map((file) => path.join(input, file));
  return {
    files: shown,
    warnings: [],
    text: `song created in ${input}\n${shown.map((file) => `    ${file}`).join("\n")}`,
  };
}

async function check(args: string[]): Promise<Result> {
  const { input } = parse(args, { json: { type: "boolean" } });
  const { file, score, audio, warnings } = await loadScore(input);
  // Some mistakes, such as dividing by zero, only happen while a note plays.
  const track = await renderScore(score, { audio });
  const text = `${file} is ready (${score.duration} s, ${track.timing.notes.length} notes)`;
  return { files: [file], warnings: [...warnings, ...track.warnings], text };
}

/** A short song is ready before anybody could read this. */
const PROGRESS_AFTER_MS = 1000;

async function exportScore(args: string[], { err }: Output): Promise<Result> {
  const { input, values } = parse(args, { json: { type: "boolean" }, output: { type: "string" } });
  const { root, score, audio, warnings } = await loadScore(input);
  const started = performance.now();
  let shown = 0;
  const track = await renderScore(score, {
    audio,
    onProgress({ done, total }) {
      const quarter = Math.floor((done / total) * 4);
      if (values.json || quarter === shown || performance.now() - started < PROGRESS_AFTER_MS) return;
      shown = quarter;
      err(`  Making the sound: ${quarter * 25}%`);
    },
  });
  const dir = (values.output as string | undefined) ?? path.join(root, "build");
  const { files } = await cancellable((signal) => writeTrack(track, dir, { signal }));
  const paths = files.map((file) => path.relative(process.cwd(), file) || file);
  return {
    files: paths,
    warnings: [...warnings, ...track.warnings],
    text: `${score.duration} s, ${track.timing.notes.length} notes\n${paths.map((file) => `    ${file}`).join("\n")}`,
  };
}

/**
 * Lets Ctrl+C clean up before it stops. Only writing needs this: before that, there is nothing to
 * clean, and Ctrl+C should stop a long render at once.
 */
async function cancellable<T>(work: (signal: AbortSignal) => Promise<T>): Promise<T> {
  const controller = new AbortController();
  const cancel = () => controller.abort(new ScoreError([CANCELLED]));
  process.once("SIGINT", cancel);
  try {
    return await work(controller.signal);
  } finally {
    process.off("SIGINT", cancel);
  }
}

const CANCELLED: Issue = {
  code: "CANCELLED",
  message: "The export was cancelled.",
  hint: "Your earlier files were not changed.",
};

const COMMANDS = new Map(Object.entries({ new: create, check, export: exportScore }));

/** Runs `flipbook score <args>` and returns the exit code. The flipbook CLI calls this. */
export async function main(
  args: string[],
  output: Output = { out: (text) => console.log(text), err: (text) => console.error(text) },
): Promise<number> {
  const [command, ...rest] = args;
  if (!command || ["help", "--help", "-h"].includes(command)) {
    output.out(HELP);
    return 0;
  }
  const json = rest.includes("--json");
  const print = (ok: boolean, files: string[], warnings: Issue[], errors: Issue[]) => {
    if (json) return output.out(JSON.stringify({ ok, files, warnings, errors }, null, 2));
    for (const warning of warnings) output.err(`  Warning ${formatIssue(warning)}`);
    for (const error of errors) output.err(`  Error ${formatIssue(error)}`);
  };
  try {
    const run = COMMANDS.get(command);
    if (!run) throw usage(`Unknown command: ${JSON.stringify(command)}.`);
    const { files, warnings, text } = await run(rest, output);
    print(true, files, warnings, []);
    if (!json) output.out(`\n  Flipbook Score: ${text}\n`);
    return 0;
  } catch (error) {
    if (!(error instanceof ScoreError)) throw error;
    print(false, [], [], error.issues);
    return error.issues.includes(CANCELLED) ? 130 : 1;
  }
}
