import { promises as fs } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import pkg from "../package.json" with { type: "json" };
import { loadEngine } from "../src/engine.js";
import { encodeWav, loadScore, MODES, renderScore, type Score, version } from "../src/index.js";
import { folder, run, yaml } from "./helpers.js";

const score = async (change = {}): Promise<Score> => {
  const dir = await folder({ "a.score.yml": yaml(change) });
  return (await loadScore(path.join(dir, "a.score.yml"))).score;
};

describe("renderScore", () => {
  it("reports the package version", () => expect(version).toBe(pkg.version));

  it("makes notes and sound of the requested length", async () => {
    const track = await renderScore(await score());
    expect([track.left.length, track.right.length]).toEqual([96000, 96000]);
    expect(track.timing.notes.length).toBeGreaterThan(3);
    expect(track.timing.notes[0]).toMatchObject({ part: "lead", time: 0 });
    expect(track.left.some((v) => Math.abs(v) > 0.05)).toBe(true);
    expect(track.left.every((v) => Math.abs(v) <= 1)).toBe(true);
  });

  it("repeats with the same seed and changes with another", async () => {
    const base = await score({ duration: "10" });
    const [a, b, c] = await Promise.all([base, base, { ...base, seed: 8 }].map((s) => renderScore(s)));
    expect(a).toEqual(b);
    expect(c!.timing.notes.map((n) => n.pitch)).not.toEqual(a!.timing.notes.map((n) => n.pitch));
  });

  it("knows every scale the reader accepts", async () => {
    const base = await score({ duration: "0.1" });
    for (const mode of MODES) {
      await expect(renderScore({ ...base, scale: { root: 57, mode } })).resolves.toBeDefined();
    }
  });

  it("explains a score the engine refuses, and keeps working", async () => {
    const melody = "{ rule: lsystem, axiom: A, grammar: { A: AAAAAAAAAA }, iterations: 12 }";
    await expect(renderScore(await score({ melody }))).rejects.toMatchObject({
      issues: [{ code: "SCORE_INVALID", hint: expect.stringContaining("fewer iterations") }],
    });
    await expect(renderScore(await score())).resolves.toBeDefined();
  });

  it("handles the longest track", async () => {
    const { left, timing } = await renderScore(await score({ duration: "300" }));
    expect(left.length).toBe(300 * 48000);
    expect(timing.duration).toBe(300);
    expect(timing.notes.at(-1)!.time).toBeGreaterThan(298);
  });

  it("counts its parts, and stops between two of them", async () => {
    const base = await score();
    const parts = ["a", "b", "c"].map((id) => ({ ...base.parts[0]!, id }));
    const seen: number[] = [];
    const onProgress = ({ done, total }: { done: number; total: number }) => {
      expect(total).toBe(3);
      seen.push(done);
    };
    await renderScore({ ...base, parts }, { onProgress });
    expect(seen).toEqual([1, 2, 3]);
    const controller = new AbortController();
    const stopped = renderScore(
      { ...base, parts },
      { signal: controller.signal, onProgress: () => controller.abort(new Error("stop")) },
    );
    await expect(stopped).rejects.toThrow("stop");
  });

  it("stops when it is cancelled first", async () => {
    await expect(renderScore(await score(), { signal: AbortSignal.abort() })).rejects.toThrow();
  });

  it("has no access to files, the network, the clock or random numbers", async () => {
    expect(WebAssembly.Module.imports(await loadEngine())).toEqual([]);
  });
});

describe("encodeWav", () => {
  it("writes 24-bit stereo samples", () => {
    const wav = encodeWav({ sampleRate: 48000, left: Float32Array.of(1, -1), right: Float32Array.of(0, 2) });
    expect(wav.length).toBe(44 + 12);
    expect([wav.readUInt16LE(22), wav.readUInt32LE(24), wav.readUInt16LE(34)]).toEqual([2, 48000, 24]);
    expect([44, 47, 50, 53].map((at) => wav.readIntLE(at, 3))).toEqual([0x7fffff, 0, -0x7fffff, 0x7fffff]);
  });
});

describe("commands", () => {
  it("checks and exports a score", async () => {
    const dir = await folder({ "a.score.yml": yaml() });
    const file = path.join(dir, "a.score.yml");
    expect(await run("check", file)).toMatchObject({ code: 0, err: "" });
    expect(await run("export", file)).toMatchObject({ code: 0, err: "" });
    const first = await fs.readFile(path.join(dir, "build/track.wav"));
    expect(first.length).toBe(44 + 2 * 48000 * 6);
    await run("export", file);
    expect((await fs.readFile(path.join(dir, "build/track.wav"))).equals(first)).toBe(true);
    expect(await fs.readdir(path.join(dir, "build"))).toEqual(["beats.json", "track.mid", "track.wav"]);
  });

  it("writes to a chosen folder and prints JSON", async () => {
    const dir = await folder({ "a.score.yml": yaml() });
    const result = await run(
      "export",
      path.join(dir, "a.score.yml"),
      "--output",
      path.join(dir, "out"),
      "--json",
    );
    expect(JSON.parse(result.out)).toMatchObject({
      ok: true,
      files: ["track.wav", "track.mid", "beats.json"].map((name) => expect.stringContaining(name)),
    });
    expect(await fs.readdir(path.join(dir, "out"))).toEqual(["beats.json", "track.mid", "track.wav"]);
  });

  it("keeps the last export when a score has a mistake", async () => {
    const dir = await folder({ "a.score.yml": yaml() });
    const file = path.join(dir, "a.score.yml");
    await run("export", file);
    await fs.writeFile(file, yaml({ duration: "0" }));
    const result = await run("export", file, "--json");
    expect(result).toMatchObject({ code: 1, err: "" });
    expect(JSON.parse(result.out)).toMatchObject({
      ok: false,
      errors: [{ code: "SCORE_INVALID", path: "duration" }],
    });
    expect((await fs.stat(path.join(dir, "build/track.wav"))).size).toBeGreaterThan(44);
  });

  it("explains a folder it cannot write to", async () => {
    const dir = await folder({ "a.score.yml": yaml(), build: "a file" });
    const result = await run("export", path.join(dir, "a.score.yml"));
    expect(result.err).toContain("[WRITE_FAILED]");
  });

  it.each([["nope"], ["constructor"], ["check", "a", "b"], ["check", "--nope"], ["export", "--output"]])(
    "explains wrong use: %s %s",
    async (...args) => {
      const result = await run(...args.filter(Boolean));
      expect(result.code).toBe(1);
      expect(result.err).toContain("[USAGE_INVALID]");
    },
  );

  it.each(["first", "band", "effects", "sounds/additive", "sounds/fm", "sounds/resonator", "sounds/noise"])(
    "checks the example %s, which is not too loud",
    async (name) => {
      const { code, err } = await run("check", `examples/${name}.score.yml`);
      expect(code).toBe(0);
      expect(err).not.toContain("LEVEL_REDUCED");
    },
  );

  it("makes a finished 15-second track that ends cleanly", async () => {
    const { score } = await loadScore("examples/track.score.yml");
    const { left, right, timing, warnings } = await renderScore(score);
    expect(warnings).toEqual([]);
    expect([left.length, right.length]).toEqual([15 * 48000, 15 * 48000]);
    const loudest = (from: number, to: number) =>
      left.subarray(from * 48000, to * 48000).reduce((max, v) => Math.max(max, Math.abs(v)), 0);
    expect(loudest(14.99, 15)).toBeLessThan(0.001);
    expect(loudest(12.9, 13.5)).toBeGreaterThan(0.3);
    // The bass and the kick share their hits, also while the tempo changes.
    const times = (id: string) => timing.notes.filter((note) => note.part === id).map((note) => note.time);
    const kicks = times("kick");
    expect(times("bass").filter((time) => kicks.includes(time)).length).toBeGreaterThanOrEqual(8);
  });

  it("tells which parts were cut off by the end", async () => {
    const base = await score();
    const part = { ...base.parts[0]!, sound: "held", to: 99 };
    const held = { ...base.sounds.basic!, envelope: { attack: 0, decay: 0, sustain: 1, release: 1 } };
    const { warnings } = await renderScore({ ...base, sounds: { held }, parts: [part] });
    expect(warnings.map(({ code }) => code)).toEqual(["NOTES_TRIMMED", "NOTES_TRIMMED"]);
    expect(warnings[0]?.message).toBe('The part "lead" runs past the end of the track, at beat 4.');
    expect(warnings[1]?.message).toContain('in: "lead"');
    expect((await renderScore({ ...base, sounds: { held }, parts: [{ ...part, to: 2 }] })).warnings).toEqual(
      [],
    );
  });

  it("says how many written notes nobody hears", async () => {
    const base = await score();
    const note = { pitch: 60, length: 0.5, strength: 0.8 };
    const part = { ...base.parts[0]!, notes: [0, 4, 9].map((beat) => ({ ...note, beat })) };
    const { warnings, timing } = await renderScore({ ...base, parts: [part] });
    expect(timing.notes).toEqual([{ part: "lead", time: 0, duration: 0.25, pitch: 60, velocity: 0.8 }]);
    expect(warnings).toMatchObject([{ code: "NOTES_TRIMMED", message: expect.stringContaining("2 notes") }]);
  });

  it("tells which effects were still heard at the end", async () => {
    const base = await score();
    const effects = [{ kind: "echo", time: 1, feedback: 0.5, mix: 0.5 }] as const;
    const part = { ...base.parts[0]!, effects: [...effects] };
    const { warnings, left } = await renderScore({ ...base, parts: [part] });
    expect(warnings.map(({ code }) => code)).toEqual(["EFFECT_TRIMMED"]);
    expect(warnings[0]!.message).toContain('in: "lead"');
    expect(Math.abs(left.at(-1)!)).toBeLessThan(1e-6);
    const early = await renderScore({ ...base, duration: 20, parts: [{ ...part, to: 2 }] });
    expect(early.warnings).toEqual([]);
  });

  it("finds a formula that fails while a note plays", async () => {
    const head = 'sounds: { bad: { kind: fm, ratio: 1, index: "1 / t" } }';
    const text = yaml({ head }).replace("- id: lead", "- id: lead\n    sound: bad");
    const dir = await folder({ "a.score.yml": text });
    for (const command of ["check", "export"]) {
      const { code, err } = await run(command, path.join(dir, "a.score.yml"));
      expect(code).toBe(1);
      expect(err).toContain("[FORMULA_INVALID] sounds.bad.index");
      expect(err).toContain("divides by zero 0.000 s");
    }
    expect(await fs.readdir(dir)).toEqual(["a.score.yml"]);
  });

  it("warns when the mix was too loud", async () => {
    const head = "sounds: { loud: { kind: additive, partials: [10] } }";
    const text = yaml({ head }).replace("- id: lead", "- id: lead\n    sound: loud");
    const file = path.join(await folder({ "a.score.yml": text }), "a.score.yml");
    expect(await run("check", file)).toMatchObject({
      code: 0,
      err: expect.stringContaining("[LEVEL_REDUCED]"),
    });
    const { left, warnings } = await renderScore((await loadScore(file)).score);
    expect(warnings.map(({ code }) => code)).toContain("LEVEL_REDUCED");
    expect(left.reduce((max, v) => Math.max(max, Math.abs(v)), 0)).toBeCloseTo(0.98, 5);
  });
});
