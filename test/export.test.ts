import { createHash } from "node:crypto";
import { promises as fs } from "node:fs";
import path from "node:path";
import { Ajv2020 } from "ajv/dist/2020.js";
import { beforeAll, describe, expect, it, vi } from "vitest";
import schema from "../schema/beats.schema.json" with { type: "json" };
import { loadScore, renderScore, type Score, type TimingMap, type Track, writeTrack } from "../src/index.js";
import { folder, run, yaml } from "./helpers.js";

const validate = new Ajv2020().compile(schema);
const readTiming = async (dir: string) =>
  JSON.parse(await fs.readFile(path.join(dir, "beats.json"), "utf8")) as TimingMap;
const sha256 = (data: Buffer) => createHash("sha256").update(data).digest("hex");

/** Reads MIDI from the outside: only what the file says, with none of the engine's knowledge. */
function readMidi(data: Uint8Array) {
  const file = Buffer.from(data);
  expect(file.toString("latin1", 0, 4)).toBe("MThd");
  expect(file.readUInt16BE(8)).toBe(1);
  const ticksPerBeat = file.readUInt16BE(12);
  const tempos: { tick: number; seconds: number; perTick: number }[] = [];
  const tracks: { name: string; end: number; notes: { on: number; off: number; pitch: number }[] }[] = [];
  let at = 14;
  while (at < file.length) {
    expect(file.toString("latin1", at, at + 4)).toBe("MTrk");
    const end = at + 8 + file.readUInt32BE(at + 4);
    at += 8;
    const track = { name: "", end: 0, notes: [] as { on: number; off: number; pitch: number }[] };
    const length = () => {
      let value = 0;
      for (;;) {
        const byte = file[at++]!;
        value = value * 128 + (byte & 0x7f);
        if (byte < 0x80) return value;
      }
    };
    let tick = 0;
    while (at < end) {
      tick += length();
      const status = file[at++]!;
      if (status === 0xff) {
        const kind = file[at++]!;
        const size = length();
        if (kind === 0x03) track.name = file.toString("latin1", at, at + size);
        if (kind === 0x51) {
          const last = tempos.at(-1);
          const seconds = last ? last.seconds + (tick - last.tick) * last.perTick : 0;
          tempos.push({ tick, seconds, perTick: file.readUIntBE(at, 3) / 1e6 / ticksPerBeat });
        }
        at += size;
        continue;
      }
      const pitch = file[at]!;
      if (status >> 4 === 9) track.notes.push({ on: tick, off: -1, pitch });
      else {
        const open = track.notes.at(-1)!;
        expect([status >> 4, open.pitch, open.off]).toEqual([8, pitch, -1]);
        open.off = tick;
      }
      at += 2;
    }
    track.end = tick;
    tracks.push(track);
  }
  const time = (tick: number) => {
    const tempo = tempos.findLast((t) => t.tick <= tick)!;
    return tempo.seconds + (tick - tempo.tick) * tempo.perTick;
  };
  return { tracks, tempos, time };
}

describe("a finished track", () => {
  let score: Score;
  let track: Track;
  beforeAll(async () => {
    ({ score } = await loadScore("examples/track.score.yml"));
    track = await renderScore(score);
  });

  it("writes three files that match", async () => {
    const dir = await folder();
    const { files } = await writeTrack(track, dir);
    expect(files).toEqual(["track.wav", "track.mid", "beats.json"].map((name) => path.join(dir, name)));
    expect((await fs.readdir(dir)).sort()).toEqual(["beats.json", "track.mid", "track.wav"]);
    const timing = await readTiming(dir);
    expect(validate(timing), JSON.stringify(validate.errors)).toBe(true);
    const wav = await fs.readFile(files[0]!);
    expect(timing.audio).toEqual({ file: "track.wav", sampleRate: 48000, sha256: sha256(wav) });
    expect((wav.length - 44) / 6 / 48000).toBe(timing.duration);
    expect(timing.duration).toBe(15);
    expect(Object.keys(timing.energy.parts).sort()).toEqual(score.parts.map((part) => part.id).sort());
    for (const values of [timing.energy.mix, ...Object.values(timing.energy.parts)]) {
      expect(values).toHaveLength(15 * 60);
      expect(Math.max(...values)).toBe(1);
    }
    for (const list of [timing.beats, timing.notes]) {
      expect(list.every((item, i) => !i || list[i - 1]!.time <= item.time)).toBe(true);
    }
    expect(timing.beats.at(-1)).toMatchObject({ index: 28, bar: 7, beat: 0 });
  });

  it("has the same notes and times in MIDI", () => {
    const { tracks, tempos, time } = readMidi(track.midi);
    expect(tracks.map(({ name }) => name)).toEqual(["", ...score.parts.map((part) => part.id)]);
    expect(tempos.length).toBeGreaterThan(100);
    for (const { name, notes, end } of tracks.slice(1)) {
      const wanted = track.timing.notes.filter((note) => note.part === name);
      expect(notes.map((note) => note.pitch)).toEqual(wanted.map((note) => note.pitch));
      for (const [i, note] of wanted.entries()) {
        // One tick is about half a millisecond.
        expect(Math.abs(time(notes[i]!.on) - note.time)).toBeLessThan(0.0005);
        expect(Math.abs(time(notes[i]!.off) - note.time - note.duration)).toBeLessThan(0.0005);
      }
      expect(Math.abs(time(end) - 15)).toBeLessThan(0.0005);
    }
  });
});

describe("timing", () => {
  const load = async (text: string) => {
    const dir = await folder({ "a.score.yml": text });
    return renderScore((await loadScore(path.join(dir, "a.score.yml"))).score);
  };

  it("lists the beats where they are heard, through tempo changes", async () => {
    const head = `tempo:
  - { beat: 0, bpm: 60 }
  - { beat: 8, bpm: 200, curve: linear }
  - { beat: 12, bpm: 90 }
sounds: { click: { kind: noise, filter: high, cutoff: 3000, envelope: { attack: 0, decay: 0.05, sustain: 0 } } }`;
    const text = yaml({ head, duration: "10", rhythm: "{ rule: steps, pattern: x, step: 1 }" });
    const { left, timing } = await load(text.replace("- id: lead", "- id: lead\n    sound: click"));
    const heard: number[] = [];
    let quiet = 10_000;
    for (const [i, value] of left.entries()) {
      if (Math.abs(value) < 0.002) quiet++;
      else {
        if (quiet > 2400) heard.push(i / 48000);
        quiet = 0;
      }
    }
    expect(heard).toHaveLength(timing.beats.length);
    expect(heard.length).toBeGreaterThan(14);
    for (const [i, beat] of timing.beats.entries()) {
      expect(Math.abs(heard[i]! - beat.time)).toBeLessThan(0.001);
    }
  });

  it("keeps MIDI exact through extreme tempo changes", async () => {
    const points = Array.from(
      { length: 40 },
      (_, i) => `{ beat: ${i * 1.3}, bpm: ${i % 2 ? 300 : 20}, curve: ${i ? "linear" : "step"} }`,
    );
    const { midi, timing } = await load(yaml({ head: `tempo: [${points.join(", ")}]`, duration: "50" }));
    const { tracks, time } = readMidi(midi);
    const worst = timing.notes.map((note, i) => Math.abs(time(tracks[1]!.notes[i]!.on) - note.time));
    // At 20 bpm, half a tick is 1.6 milliseconds.
    expect(Math.max(...worst)).toBeLessThan(0.002);
  });

  it("agrees about blocks in MIDI and timing, and leaves out muted parts", async () => {
    const part = "{ id: drum, mute: true, rhythm: { rule: steps, pattern: x }, melody: { rule: markov } }";
    const text = `${yaml({ duration: "8" })}    blocks: [{ from: 0, to: 4 }, { from: 8, to: 12 }]\n  - ${part}\n`;
    const dir = await folder({ "a.score.yml": text });
    const { code, err } = await run("export", path.join(dir, "a.score.yml"), "--output", dir);
    expect(code).toBe(0);
    expect(err).toContain('Muted, so missing from the track: "drum"');
    const timing = await readTiming(dir);
    expect(validate(timing), JSON.stringify(validate.errors)).toBe(true);
    const notes = timing.notes.filter((note) => note.part === "lead");
    expect(timing.notes).toEqual(notes);
    const half = notes.length / 2;
    // At 120 beats per minute, 8 beats take 4 seconds.
    expect(notes.slice(half).map((n) => [n.time, n.pitch])).toEqual(
      notes.slice(0, half).map((n) => [n.time + 4, n.pitch]),
    );
    expect(Math.max(...timing.energy.parts.drum!)).toBe(0);
    const [, lead, drum] = readMidi(await fs.readFile(path.join(dir, "track.mid"))).tracks;
    expect(lead!.notes.map((n) => n.pitch)).toEqual(notes.map((n) => n.pitch));
    expect(drum).toMatchObject({ name: "drum", notes: [] });
  });

  it("writes a silent track", async () => {
    const track = await load(yaml({ rhythm: "{ rule: euclidean, pulses: 0, steps: 4 }" }));
    const dir = await folder();
    await writeTrack(track, dir);
    const timing = await readTiming(dir);
    expect(validate(timing)).toBe(true);
    expect([timing.notes, new Set(timing.energy.mix)]).toEqual([[], new Set([0])]);
    expect(timing.beats).toHaveLength(4);
    expect(readMidi(track.midi).tracks[1]!.notes).toEqual([]);
  });

  it("matches the published example", async () => {
    const dir = await folder();
    const { score } = await loadScore("schema/example/example.score.yml");
    await writeTrack(await renderScore(score), dir);
    for (const name of ["beats.json", "track.wav"]) {
      const [now, published] = await Promise.all(
        [dir, "schema/example"].map((d) => fs.readFile(path.join(d, name))),
      );
      expect(
        now!.equals(published!),
        `${name} changed; run npm run example, then update flipbook-motion`,
      ).toBe(true);
    }
    expect(validate(await readTiming("schema/example"))).toBe(true);
  });
});

describe("a failed export", () => {
  const FILES = ["beats.json", "track.mid", "track.wav"];
  const contents = async (dir: string) =>
    Promise.all(FILES.map(async (name) => sha256(await fs.readFile(path.join(dir, name)))));
  const make = async (seed: number, duration = "1") => {
    const text = yaml({ duration }).replace("seed: 7", `seed: ${seed}`);
    const file = path.join(await folder({ "a.score.yml": text }), "a.score.yml");
    return { file, track: await renderScore((await loadScore(file)).score) };
  };

  it("replaces the whole set when it works", async () => {
    const dir = await folder();
    await writeTrack((await make(1)).track, dir);
    const before = await contents(dir);
    await writeTrack((await make(2)).track, dir);
    const after = await contents(dir);
    expect(after.every((hash, i) => hash !== before[i])).toBe(true);
    expect((await fs.readdir(dir)).sort()).toEqual(FILES);
  });

  it.each(FILES)("puts the old files back when %s cannot be replaced", async (blocked) => {
    const dir = await folder();
    await writeTrack((await make(1)).track, dir);
    const others = FILES.filter((name) => name !== blocked);
    const read = () =>
      Promise.all(others.map(async (name) => sha256(await fs.readFile(path.join(dir, name)))));
    const before = await read();
    await fs.rm(path.join(dir, blocked));
    await fs.mkdir(path.join(dir, blocked));
    await fs.writeFile(path.join(dir, blocked, "mine.txt"), "keep");
    await expect(writeTrack((await make(2)).track, dir)).rejects.toMatchObject({
      issues: [{ code: "WRITE_FAILED" }],
    });
    expect(await read()).toEqual(before);
    expect(await fs.readFile(path.join(dir, blocked, "mine.txt"), "utf8")).toBe("keep");
    expect((await fs.readdir(dir)).sort()).toEqual(FILES);
  });

  it("leaves nothing behind in a new folder", async () => {
    const dir = await folder();
    await fs.mkdir(path.join(dir, "beats.json"));
    await expect(writeTrack((await make(1)).track, dir)).rejects.toThrow("WRITE_FAILED");
    expect(await fs.readdir(dir)).toEqual(["beats.json"]);
  });

  it("says how far a slow export is", async () => {
    const { file } = await make(1);
    expect((await run("export", file)).err).not.toContain("%");
    // Every look at the clock is two seconds later.
    let now = 0;
    const clock = vi.spyOn(performance, "now").mockImplementation(() => (now += 2000));
    try {
      expect((await run("export", file)).err).toContain("Making the sound: 100%");
      const { out, err } = await run("export", file, "--json");
      expect(JSON.parse(out)).toMatchObject({ ok: true });
      expect(err).toBe("");
    } finally {
      clock.mockRestore();
    }
  });

  it("keeps the earlier set after Ctrl+C", async () => {
    const { file } = await make(1, "30");
    const build = path.join(path.dirname(file), "build");
    expect((await run("export", file)).code).toBe(0);
    const before = await contents(build);
    await fs.writeFile(file, (await fs.readFile(file, "utf8")).replace("seed: 1", "seed: 2"));
    const listeners = process.listenerCount("SIGINT");
    const exporting = run("export", file);
    while (!(await fs.readdir(build)).some((name) => name.startsWith(".track-"))) {
      await new Promise((resolve) => setImmediate(resolve));
    }
    process.emit("SIGINT");
    const result = await exporting;
    expect(result.code).toBe(130);
    expect(result.err).toContain("[CANCELLED]");
    expect(await contents(build)).toEqual(before);
    expect((await fs.readdir(build)).sort()).toEqual(FILES);
    expect(process.listenerCount("SIGINT")).toBe(listeners);
  });
});

// Made with Score 0.3.0. A change here means that songs people already have would sound different.
describe("songs from earlier versions", () => {
  it.each([
    ["starter/track", "16107c69dd639a7e", "d44ba185539dfee2", "2513f1da89fd53cf"],
    ["examples/band", "ffa4e996adb8d711", "68002cd54b704648", "2cc5cebf4aff213e"],
    ["examples/first", "72fa65bff65a1baf", "414e0c64c5445765", "648cf69d660eaa57"],
    ["examples/track", "fc4a1e4a096cd53d", "943df2b6de595d9c", "d64ad2685c9aed21"],
  ])("exports %s exactly as before", async (name, ...before) => {
    const { score } = await loadScore(new URL(`../${name}.score.yml`, import.meta.url).pathname);
    const { files } = await writeTrack(await renderScore(score), await folder({}));
    const now = await Promise.all(files.map(async (file) => sha256(await fs.readFile(file)).slice(0, 16)));
    expect(now).toEqual(before);
  });
});
