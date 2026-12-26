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
    expect(track.notes.length).toBeGreaterThan(3);
    expect(track.notes[0]).toMatchObject({ part: "lead", time: 0 });
    expect(track.left.some((v) => Math.abs(v) > 0.05)).toBe(true);
    expect(track.left.every((v) => Math.abs(v) <= 1)).toBe(true);
  });

  it("repeats with the same seed and changes with another", async () => {
    const base = await score({ duration: "10" });
    const [a, b, c] = await Promise.all([base, base, { ...base, seed: 8 }].map((s) => renderScore(s)));
    expect(a).toEqual(b);
    expect(c!.notes.map((n) => n.pitch)).not.toEqual(a!.notes.map((n) => n.pitch));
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
      issues: [{ code: "SCORE_INVALID", message: expect.stringContaining("fewer iterations") }],
    });
    await expect(renderScore(await score())).resolves.toBeDefined();
  });

  it("handles the longest track", async () => {
    expect((await renderScore(await score({ duration: "60" }))).left.length).toBe(60 * 48000);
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
    const first = await fs.readFile(path.join(dir, "build/preview.wav"));
    expect(first.length).toBe(44 + 2 * 48000 * 6);
    await run("export", file);
    expect((await fs.readFile(path.join(dir, "build/preview.wav"))).equals(first)).toBe(true);
    expect(await fs.readdir(path.join(dir, "build"))).toEqual(["preview.wav"]);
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
      files: [expect.stringContaining("preview.wav")],
    });
    expect(await fs.readdir(path.join(dir, "out"))).toEqual(["preview.wav"]);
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
    expect((await fs.stat(path.join(dir, "build/preview.wav"))).size).toBeGreaterThan(44);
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

  it("checks the example", async () => {
    expect(await run("check", "examples/first.score.yml")).toMatchObject({ code: 0 });
  });
});
