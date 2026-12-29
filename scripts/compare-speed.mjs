// Compares the engine as WebAssembly and as native Rust, on the same score.
// Run: npm run speed
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import path from "node:path";
import { cargo } from "./cargo.mjs";

const RUNS = 9;
const DURATION = 15;
// A busy 15-second track: 16 parts playing eighth notes, four with each kind of sound.
const envelope = { attack: 0.005, decay: 0.3, sustain: 0.5, release: 0.2 };
const sounds = {
  s0: { kind: "additive", partials: [1, 0.5, 0.33, 0.25, 0.2, "0.2 * exp(-3 * t)"], envelope },
  s1: { kind: "fm", ratio: 2.01, index: "4 * exp(-3 * t)", envelope },
  s2: { kind: "resonator", modes: [1, 2, 3, 4, 5, 6], decay: 1.5, envelope },
  s3: { kind: "noise", filter: "band", cutoff: "freq * 4", q: 2, envelope },
};
const parts = Array.from({ length: 16 }, (_, i) => ({
  id: `p${i}`,
  sound: `s${i % 4}`,
  rhythm: { rule: "euclidean", pulses: 16, steps: 16, rotate: 0, step: 0.5, gate: 1, chance: 1 },
  from: 0,
  gain: 1,
  pan: i / 8 - 1,
  melody: { rule: "markov", order: 1, octaves: 4, octave: i % 2 },
}));
const scale = { root: 36, mode: "minor" };
const json = Buffer.from(
  JSON.stringify({
    seed: 1,
    duration: DURATION,
    beatsPerBar: 4,
    tempo: [{ beat: 0, bpm: 60, curve: "step" }],
    scale,
    sounds,
    parts,
  }),
);

const median = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
const fnv = (channels) => {
  let hash = 0xcbf29ce484222325n;
  for (const channel of channels) {
    for (const byte of new Uint8Array(channel.buffer, channel.byteOffset, channel.byteLength)) {
      hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
    }
  }
  return hash.toString(16).padStart(16, "0");
};

async function webAssembly() {
  const module = await WebAssembly.compile(readFileSync(new URL("../wasm/engine.wasm", import.meta.url)));
  const times = [];
  let hash;
  let notes;
  for (let run = 0; run < RUNS; run++) {
    const { exports } = await WebAssembly.instantiate(module, {});
    const start = performance.now();
    const at = exports.score_alloc(json.length);
    new Uint8Array(exports.memory.buffer, at, json.length).set(json);
    const read = (at) => new Uint32Array(exports.memory.buffer, at, 6);
    const text = (from, size) => Buffer.from(exports.memory.buffer, from, size).toString();
    const answer = ([status, from, size]) => {
      if (status !== 0) throw new Error(text(from, size));
      return JSON.parse(text(from, size));
    };
    const render = answer(read(exports.score_start(at, json.length)));
    while (answer(read(exports.score_step(render))));
    const output = exports.score_finish(render);
    times.push(performance.now() - start);
    const [, , , left, right, length] = read(output);
    hash ??= fnv([left, right].map((from) => new Float32Array(exports.memory.buffer, from, length)));
    notes ??= answer(read(output)).notes;
  }
  return { times, hash, notes };
}

function native() {
  const dir = mkdtempSync(path.join(tmpdir(), "score-speed-"));
  try {
    const file = path.join(dir, "input.json");
    writeFileSync(file, json);
    const args = ["run", "--release", "--quiet", "--example", "bench", "--", file, String(RUNS)];
    return JSON.parse(cargo(args, { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" }).stdout);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const wasm = await webAssembly();
const results = {
  "Native Rust": native(),
  "WebAssembly in Node": wasm,
};
const base = median(results["Native Rust"].times);
console.log(
  `${cpus()[0].model}, Node ${process.versions.node}, ${wasm.notes.length} notes, ${DURATION} s, ${RUNS} runs\n`,
);
console.log("| Build | Median | Fastest | Slowest | Against native |\n| --- | --- | --- | --- | --- |");
for (const [name, { times }] of Object.entries(results)) {
  const ms = (v) => `${v.toFixed(0)} ms`;
  const mid = median(times);
  console.log(
    `| ${name} | ${ms(mid)} | ${ms(Math.min(...times))} | ${ms(Math.max(...times))} | ${(mid / base).toFixed(2)}x |`,
  );
}
const same = results["Native Rust"].hash === results["WebAssembly in Node"].hash;
console.log(`\nNative and WebAssembly samples are ${same ? "identical" : "DIFFERENT"}.`);
