import { promises as fs } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach } from "vitest";
import { main } from "../src/cli.js";

const made: string[] = [];
afterEach(async () => {
  await Promise.all(made.splice(0).map((dir) => fs.rm(dir, { recursive: true, force: true })));
});

export async function folder(files: Record<string, string | Uint8Array> = {}): Promise<string> {
  const dir = await fs.realpath(await fs.mkdtemp(path.join(tmpdir(), "score-test-")));
  made.push(dir);
  for (const [file, data] of Object.entries(files)) {
    await fs.mkdir(path.dirname(path.join(dir, file)), { recursive: true });
    await fs.writeFile(path.join(dir, file), data);
  }
  return dir;
}

/** A WAV file. `at` gives the value of a sample, for each channel. */
export function wav({
  frames = 48_000,
  channels = 1,
  rate = 48_000,
  bits = 16,
  float = false,
  before = Buffer.alloc(0),
  at = (i: number, channel: number) => (0.5 - 0.2 * channel) * Math.sin(i / 20),
} = {}): Buffer {
  const frame = (channels * bits) / 8;
  const data = Buffer.alloc(frames * frame);
  for (let i = 0; i < frames; i++) {
    for (let c = 0; c < channels; c++) {
      const [place, value] = [i * frame + (c * bits) / 8, at(i, c)];
      if (float) data[bits === 32 ? "writeFloatLE" : "writeDoubleLE"](value, place);
      else if (bits === 8) data.writeUInt8(Math.round(value * 127) + 128, place);
      else data.writeIntLE(Math.round(value * (2 ** (bits - 1) - 1)), place, bits / 8);
    }
  }
  const head = Buffer.alloc(36);
  head.write("RIFF");
  head.writeUInt32LE(36 + before.length + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(float ? 3 : 1, 20);
  head.writeUInt16LE(channels, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * frame, 28);
  head.writeUInt16LE(frame, 32);
  head.writeUInt16LE(bits, 34);
  const chunk = Buffer.alloc(8);
  chunk.write("data");
  chunk.writeUInt32LE(data.length, 4);
  return Buffer.concat([head, before, chunk, data]);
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
