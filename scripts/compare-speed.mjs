// Compares the engine as WebAssembly, as native Rust and as plain JavaScript, on the same notes.
// Run: npm run speed
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import path from "node:path";
import { cargo } from "./cargo.mjs";

const RUNS = 9;
const DURATION = 15;
const RATE = 48000;
// A busy 15-second track: 16 parts playing eighth notes that overlap.
const notes = [];
for (let part = 0; part < 16; part++) {
  for (let i = 0; i < 60; i++) {
    notes.push({
      time: i * 0.25,
      duration: 0.5,
      pitch: 36 + ((part * 5 + i * 7) % 48),
      velocity: 0.5,
      pan: part / 8 - 1,
    });
  }
}
const json = Buffer.from(JSON.stringify({ duration: DURATION, notes }));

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
  for (let run = 0; run < RUNS; run++) {
    const { exports } = await WebAssembly.instantiate(module, {});
    const start = performance.now();
    const at = exports.score_alloc(json.length);
    new Uint8Array(exports.memory.buffer, at, json.length).set(json);
    const output = exports.score_render(at, json.length);
    times.push(performance.now() - start);
    const [status, left, right, length] = new Uint32Array(exports.memory.buffer, output, 4);
    if (status !== 0) throw new Error("The engine failed");
    hash ??= fnv([left, right].map((from) => new Float32Array(exports.memory.buffer, from, length)));
  }
  return { times, hash };
}

function sine(turns) {
  const x = turns - Math.floor(turns + 0.5);
  const size = Math.abs(x);
  const folded = Math.min(size, 0.5 - size) * 2 * Math.PI;
  const z = folded * folded;
  const series =
    1 +
    z *
      (-1 / 6 +
        z * (1 / 120 + z * (-1 / 5040 + z * (1 / 362880 + z * (-1 / 39916800 + z * (1 / 6227020800))))));
  return x < 0 ? -folded * series : folded * series;
}

/** The same algorithm as engine/src/render.rs, without the input checks. */
function javaScript() {
  const times = [];
  const block = new Float64Array(256);
  const step = Math.exp(-3 / RATE);
  for (let run = 0; run < RUNS; run++) {
    const start = performance.now();
    const input = JSON.parse(json);
    const frames = Math.round(input.duration * RATE);
    const left = new Float64Array(frames);
    const right = new Float64Array(frames);
    for (const note of input.notes) {
      const freq = 440 * 2 ** ((note.pitch - 69) / 12);
      const first = Math.round(note.time * RATE);
      const count = Math.min(Math.round(note.duration * RATE), frames - first);
      const angle = ((note.pan + 1) * Math.PI) / 4;
      const gainLeft = note.velocity * 0.2 * Math.cos(angle);
      const gainRight = note.velocity * 0.2 * Math.sin(angle);
      let partials = 0;
      while (partials < 6 && freq * (partials + 1) < RATE / 2) partials++;
      let level = 1;
      for (let offset = 0; offset < count; offset += 256) {
        block.fill(0);
        for (let n = 1; n <= partials; n++) {
          const turns = (freq * n) / RATE;
          for (let i = 0; i < 256; i++) block[i] += sine(turns * (offset + i)) / n;
        }
        for (let i = 0; i < 256 && offset + i < count; i++) {
          const t = (offset + i) / RATE;
          const fade = Math.max(0, Math.min(1, t / 0.005, (note.duration - t) / 0.03));
          const value = block[i] * level * fade;
          level *= step;
          left[first + offset + i] += value * gainLeft;
          right[first + offset + i] += value * gainRight;
        }
      }
    }
    let peak = 0;
    for (let i = 0; i < frames; i++) peak = Math.max(peak, Math.abs(left[i]), Math.abs(right[i]));
    const gain = peak > 0.98 ? 0.98 / peak : 1;
    Float32Array.from(left, (v) => v * gain);
    Float32Array.from(right, (v) => v * gain);
    times.push(performance.now() - start);
  }
  return { times };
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

const results = {
  "Native Rust": native(),
  "WebAssembly in Node": await webAssembly(),
  "Plain JavaScript": javaScript(),
};
const base = median(results["Native Rust"].times);
console.log(
  `${cpus()[0].model}, Node ${process.versions.node}, ${notes.length} notes, ${DURATION} s, ${RUNS} runs\n`,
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
