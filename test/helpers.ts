import { promises as fs } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach } from "vitest";
import { main } from "../src/cli.js";

const made: string[] = [];
afterEach(async () => {
  await Promise.all(made.splice(0).map((dir) => fs.rm(dir, { recursive: true, force: true })));
});

export async function folder(files: Record<string, string> = {}): Promise<string> {
  const dir = await fs.realpath(await fs.mkdtemp(path.join(tmpdir(), "score-test-")));
  made.push(dir);
  for (const [file, data] of Object.entries(files)) await fs.writeFile(path.join(dir, file), data);
  return dir;
}

export const RHYTHM = "{ rule: euclidean, pulses: 5, steps: 16 }";
export const MELODY = "{ rule: markov, octaves: 2 }";

/** A valid score. Each option replaces one part of it. */
export function yaml({
  head = "",
  rhythm = RHYTHM,
  melody = MELODY,
  duration = "2",
  scale = "",
} = {}): string {
  return `version: 1
seed: 7
duration: ${duration}
scale: ${scale || "{ root: A3, mode: minor_pentatonic }"}
${head}
parts:
  - id: lead
    rhythm: ${rhythm}
    melody: ${melody}
`;
}

export async function run(...args: string[]) {
  const out: string[] = [];
  const err: string[] = [];
  const code = await main(args, { out: (text) => out.push(text), err: (text) => err.push(text) });
  return { code, out: out.join("\n"), err: err.join("\n") };
}
