import path from "node:path";
import { parseArgs, type ParseArgsConfig } from "node:util";
import { renderScore } from "./engine.js";
import { formatIssue, type Issue, ScoreError } from "./issues.js";
import { loadScore } from "./score.js";
import { writeTrack } from "./write.js";

const HELP = `Flipbook Score

Usage:
  flipbook score check [path] [--json]
  flipbook score export [path] [--output <dir>] [--json]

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

function parse(args: string[], options: ParseArgsConfig["options"]) {
  try {
    const { values, positionals } = parseArgs({ args, options, allowPositionals: true });
    if (positionals.length > 1) throw new Error("Give one path at a time.");
    return { values: values as Record<string, unknown>, input: positionals[0] ?? "." };
  } catch (error) {
    throw usage((error as Error).message.split(/\.\s/)[0]!.replace(/\.?$/, "."));
  }
}

async function check(args: string[]): Promise<Result> {
  const { input } = parse(args, { json: { type: "boolean" } });
  const { file, score, warnings } = await loadScore(input);
  // Some mistakes, such as dividing by zero, only happen while a note plays.
  const track = await renderScore(score);
  const text = `${file} is ready (${score.duration} s, ${track.timing.notes.length} notes)`;
  return { files: [file], warnings: [...warnings, ...track.warnings], text };
}

async function exportScore(args: string[]): Promise<Result> {
  const { input, values } = parse(args, { json: { type: "boolean" }, output: { type: "string" } });
  const { root, score, warnings } = await loadScore(input);
  const track = await renderScore(score);
  const dir = (values.output as string | undefined) ?? path.join(root, "build");
  const { files } = await cancellable((signal) => writeTrack(track, dir, { signal }));
  const shown = files.map((file) => path.relative(process.cwd(), file) || file);
  return {
    files: shown,
    warnings: [...warnings, ...track.warnings],
    text: `${score.duration} s, ${track.timing.notes.length} notes\n${shown.map((file) => `    ${file}`).join("\n")}`,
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
    const run = command === "check" ? check : command === "export" ? exportScore : null;
    if (!run) throw usage(`Unknown command: ${JSON.stringify(command)}.`);
    const { files, warnings, text } = await run(rest);
    print(true, files, warnings, []);
    if (!json) output.out(`\n  Flipbook Score: ${text}\n`);
    return 0;
  } catch (error) {
    if (!(error instanceof ScoreError)) throw error;
    print(false, [], [], error.issues);
    return error.issues.includes(CANCELLED) ? 130 : 1;
  }
}
