import { promises as fs } from "node:fs";
import path from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { createEngine, type Engine, inspectWav, readWav } from "../src/browser.js";
import { audioIn, loadScore, renderScore, ScoreError } from "../src/index.js";
import { folder, run, wav, yaml } from "./helpers.js";

let engine: Engine;
beforeAll(async () => {
  engine = await createEngine(await fs.readFile(new URL("../wasm/engine.wasm", import.meta.url)));
});

/** A song of 2 seconds, or 4 beats, with a recording. */
const song = (audio = "{ src: assets/voice.wav, at: 1 }", more = "") =>
  `${yaml()}  - id: voice\n    audio: ${audio}\n${more}`;
const project = (text = song(), voice: Uint8Array = wav()) =>
  folder({ "a.score.yml": text, "assets/voice.wav": voice });
const load = async (dir: string) => loadScore(path.join(dir, "a.score.yml"));
const issues = async (dir: string) => {
  const error = await load(dir).then(
    () => null,
    (e: unknown) => e,
  );
  expect(error).toBeInstanceOf(ScoreError);
  return (error as ScoreError).issues;
};
const samplesOf = (bytes: Uint8Array) => {
  const { samples, problem } = readWav(bytes);
  if (!samples) throw new Error(problem.message);
  return samples;
};

describe("WAV files", () => {
  it.each([
    [8, false, 2],
    [16, false, 4],
    [24, false, 6],
    [32, false, 6],
    [32, true, 6],
    [64, true, 6],
  ])("reads %i bits, float: %s", (bits, float, digits) => {
    const samples = samplesOf(wav({ bits, float, frames: 100 }));
    expect(samples).toHaveLength(100);
    samples.forEach((value, i) => expect(value).toBeCloseTo(0.5 * Math.sin(i / 20), digits - 1));
  });

  it("mixes two channels to one", () => {
    const samples = samplesOf(wav({ channels: 2, frames: 100 }));
    samples.forEach((value, i) => expect(value).toBeCloseTo(0.4 * Math.sin(i / 20), 4));
  });

  it("goes past other chunks, also with an odd length", () => {
    const before = Buffer.concat([Buffer.from("LIST"), Buffer.from([3, 0, 0, 0]), Buffer.from("abc\\0")]);
    expect(samplesOf(wav({ before: before.subarray(0, 12), frames: 10 }))).toHaveLength(10);
  });

  it("reads a piece without the rest", () => {
    const file = wav({
      before: Buffer.concat([Buffer.from("junk"), Buffer.from([0, 1, 0, 0]), Buffer.alloc(256)]),
    });
    for (const size of [8, 30, 60, 300]) expect(inspectWav(file.subarray(0, size), file.length)).toBeNull();
    const { layout } = inspectWav(file.subarray(0, 400), file.length)!;
    const { start, frameSize, frames, decode } = layout!;
    expect(frames).toBe(48_000);
    const piece = decode(file.subarray(start + 100 * frameSize, start + 200 * frameSize));
    expect(piece).toEqual(samplesOf(file).slice(100, 200));
  });

  it("explains what it cannot read", () => {
    const good = wav({ frames: 100 });
    const at = (place: number, ...bytes: number[]) => {
      const copy = Buffer.from(good);
      copy.set(bytes, place);
      return copy;
    };
    for (const [bytes, message] of [
      [Buffer.from("ID3 an MP3 file"), "not a WAV file"],
      [new Uint8Array(), "not a WAV file"],
      [good.subarray(0, 150), "end of the recording is missing"],
      [good.subarray(0, 36), "no sound"],
      [at(16, 4), "damaged"],
      [at(16, 0xff, 0xff, 0xff, 0x7f), "damaged"],
      [at(20, 85), "kind of WAV file"],
      [at(32, 3), "damaged"],
      [wav({ rate: 44_100 }), "44,100 samples a second instead of 48,000"],
      [wav({ channels: 6, frames: 10 }), "6 channels"],
      [wav({ frames: 0 }), "no sound"],
      [wav({ bits: 8, frames: 300 * 48_000 + 1, at: () => 0 }), "longer than 300 seconds"],
      [wav({ bits: 32, float: true, frames: 10, at: () => NaN }), "damaged"],
      [new Uint8Array(100_000_001), "larger than 100 MB"],
    ] as const) {
      expect(readWav(bytes)).toMatchObject({
        samples: null,
        problem: { message: expect.stringContaining(message) },
      });
    }
  });
});

describe("a part with a recording", () => {
  it("plays on its beat as it was recorded, without notes", async () => {
    const { score, audio } = await load(
      await project(song("{ src: assets/voice.wav, at: 1, from: 0.25, to: 0.5 }")),
    );
    const voice = samplesOf(wav());
    const { left, timing, warnings } = await renderScore({ ...score, parts: [score.parts[1]!] }, { audio });
    // Beat 1 is at half a second. The ends that were cut fade for 240 samples.
    expect(left.subarray(0, 24_000).every((v) => v === 0)).toBe(true);
    for (const i of [240, 5000, 11_700]) expect(left[24_000 + i]).toBeCloseTo(voice[12_000 + i]!, 6);
    expect(Math.abs(left[24_010]!)).toBeLessThan(0.05);
    expect(left.subarray(36_000).every((v) => v === 0)).toBe(true);
    expect(timing.notes).toEqual([]);
    expect(Math.max(...timing.energy.parts.voice!)).toBe(1);
    expect(timing.energy.parts.voice!.slice(0, 29).every((v) => v === 0)).toBe(true);
    expect(warnings).toEqual([]);
  });

  it.each([
    ["alone", ""],
    ["with a trim", ""],
    ["with effects", "    effects: [{ kind: echo, time: 0.5 }, { kind: filter, cutoff: 900 }]\n"],
  ])("sounds the same in sections as in the track, %s", async (name, more) => {
    const trim = name === "with a trim" ? ", from: 0.3, to: 0.71" : "";
    const { score, audio } = await load(
      await project(song(`{ src: assets/voice.wav, at: 1.3${trim} }`, more)),
    );
    const only = { ...score, parts: [score.parts[1]!] };
    const { left } = await renderScore(only, { audio });
    const all = await audio("assets/voice.wav");
    const step = 800 * 13;
    for (let from = 0; from < left.length; from += step) {
      const range = engine.audioRange(only, "voice", from, from + step);
      const { samples } = engine.renderSection(
        only,
        "voice",
        from,
        from + step,
        all.subarray(range.from, range.to),
      );
      expect(samples).toHaveLength(Math.min(step, left.length - from));
      samples.forEach((value, i) => {
        if (Math.abs(value - left[from + i]!) > (more ? 3e-5 : 1e-7)) expect(value).toBe(left[from + i]);
      });
    }
    // As Studio does it: the effects go on from the section before.
    const plain = { ...only, parts: [{ ...only.parts[0]!, effects: [] }] };
    let memory: Uint8Array | undefined;
    for (let from = 0; from < left.length; from += step) {
      const range = engine.audioRange(plain, "voice", from, from + step);
      const own = engine.renderSection(plain, "voice", from, from + step, all.subarray(range.from, range.to));
      const section = engine.renderEffects(only, "voice", from, own.samples, memory);
      memory = section.memory;
      section.samples.forEach((value, i) => {
        if (Math.abs(value - left[from + i]!) > 1e-6) expect(value).toBe(left[from + i]);
      });
    }
  });

  it("mixes like other parts", async () => {
    const { score, audio } = await load(await project(song(undefined, "    gain: 0.5\n    pan: -1\n")));
    const voice = score.parts[1]!;
    const { left, right } = await renderScore({ ...score, parts: [voice] }, { audio });
    expect(left[30_000]).toBeCloseTo(samplesOf(wav())[6000]! * 0.5 * Math.SQRT2, 5);
    expect(right.every((v) => v === 0)).toBe(true);
    const muted = await renderScore({ ...score, parts: [{ ...voice, mute: true }] }, { audio });
    expect(muted.left.every((v) => v === 0)).toBe(true);
    expect(muted.warnings.map(({ code }) => code)).toEqual(["PART_MUTED"]);
  });

  it("is cut at the end of the track, and says so", async () => {
    const long = wav({ frames: 48_000 * 10, bits: 24, channels: 2 });
    const { score, audio } = await load(await project(song(), long));
    const { left, warnings } = await renderScore(score, { audio });
    expect(left).toHaveLength(96_000);
    expect(Math.abs(left.at(-1)!)).toBeLessThan(1e-6);
    expect(warnings).toMatchObject([
      {
        code: "AUDIO_TRIMMED",
        message: 'The recording in the part "voice" is longer than the track, so its end is not heard.',
      },
    ]);
    const late = await load(await project(song("{ src: assets/voice.wav, at: 90 }")));
    const track = await renderScore(late.score, { audio: late.audio });
    expect(track.warnings[0]!.message).toContain("starts after the track");
    // A short one that ends in time is no reason for a warning.
    const fine = await load(await project(song("{ src: assets/voice.wav, at: 2 }")));
    expect((await renderScore(fine.score, { audio: fine.audio })).warnings).toEqual([]);
  });

  it("needs its samples", async () => {
    const { score } = await load(await project());
    await expect(renderScore(score)).rejects.toThrow(/option "audio"/);
    expect(() => engine.renderSection(score, "voice", 0, 48_000)).toThrow(/needs its samples/);
    expect(() => engine.renderSection(score, "voice", 0, 48_000, new Float32Array(48_000))).toThrow(
      /more samples/,
    );
    expect(() => engine.audioRange(score, "lead", 0, 48_000)).toThrow(/no recording/);
    expect(engine.plan(score).notes.every((note) => note.part === "lead")).toBe(true);
  });

  it("is refused with a reason when its file cannot be used", async () => {
    const outside = path.relative(await folder(), "/etc/voice.wav");
    for (const [audio, bytes, code, field, message] of [
      ["{ src: assets/other.wav, at: 1 }", wav(), "ASSET_MISSING", ".src", "was not found"],
      [`{ src: "../voice.wav", at: 1 }`, wav(), "PATH_OUTSIDE_PROJECT", ".src", "outside the project"],
      [`{ src: "${outside}", at: 1 }`, wav(), "PATH_OUTSIDE_PROJECT", ".src", "outside the project"],
      [undefined, wav({ rate: 44_100 }), "AUDIO_INVALID", ".src", "44,100 samples"],
      [undefined, wav().subarray(0, 5000), "AUDIO_INVALID", ".src", "end of the recording is missing"],
      ["{ src: assets/voice.wav, at: 1, from: 3 }", wav(), "SCORE_INVALID", ".from", "only 1 seconds long"],
      ["{ src: assets/voice.mp3, at: 1 }", wav(), "SCORE_INVALID", ".src", "not a WAV file"],
      ["{ src: assets/voice.wav }", wav(), "SCORE_INVALID", ".at", "at"],
      ["{ at: 1 }", wav(), "SCORE_INVALID", ".src", "src"],
      ["{ src: assets/voice.wav, at: 1, from: 2, to: 1 }", wav(), "SCORE_INVALID", ".to", "1"],
    ] as const) {
      const found = await issues(await project(song(audio), bytes));
      expect(found).toEqual([
        expect.objectContaining({
          ...{ code, path: `parts[1].audio${field}`, file: "a.score.yml", line: expect.any(Number) },
          message: expect.stringContaining(message),
        }),
      ]);
    }
    // A link that leaves the project.
    const dir = await project();
    const other = await folder({ "voice.wav": wav() });
    await fs.rm(path.join(dir, "assets/voice.wav"));
    await fs.symlink(path.join(other, "voice.wav"), path.join(dir, "assets/voice.wav"));
    expect(await issues(dir)).toMatchObject([{ code: "PATH_OUTSIDE_PROJECT" }]);
    await expect(audioIn(dir)("assets/voice.wav")).rejects.toThrow(/PATH_OUTSIDE_PROJECT/);
  });

  it("has nothing of a part with notes", async () => {
    const more =
      "    sound: basic\n    rhythm: { rule: euclidean, pulses: 1, steps: 4 }\n    notes: []\n    from: 1\n";
    const found = await issues(await project(song(undefined, more)));
    expect(found.map((issue) => issue.path)).toEqual(
      ["sound", "rhythm", "notes", "from"].map((key) => `parts[1].${key}`),
    );
  });

  it("goes through the command line, also in a project folder", async () => {
    const dir = await folder({
      "project.yml": "score: music/track.score.yml\n",
      "music/track.score.yml": song(),
      "assets/voice.wav": wav(),
    });
    expect(await run("check", dir)).toMatchObject({ code: 0, err: "" });
    expect(await run("export", dir)).toMatchObject({ code: 0, err: "" });
    const timing = JSON.parse(await fs.readFile(path.join(dir, "build/beats.json"), "utf8")) as {
      energy: { parts: Record<string, number[]> };
    };
    expect(Object.keys(timing.energy.parts)).toEqual(["lead", "voice"]);
  });
});
