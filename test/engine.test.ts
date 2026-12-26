import { describe, expect, it } from "vitest";
import pkg from "../package.json" with { type: "json" };
import { loadEngine } from "../src/engine.js";
import { EngineError, renderNotes, version } from "../src/index.js";

const note = { time: 0, duration: 0.5, pitch: 69, velocity: 0.8 };

describe("engine", () => {
  it("reports the package version", () => expect(version).toBe(pkg.version));

  it("returns stereo audio of the requested length", async () => {
    const { left, right, sampleRate } = await renderNotes({ duration: 1, notes: [note] });
    expect(sampleRate).toBe(48000);
    expect([left.length, right.length]).toEqual([48000, 48000]);
    expect(left.some((v) => Math.abs(v) > 0.05)).toBe(true);
    expect(left.every((v) => Number.isFinite(v) && Math.abs(v) <= 1)).toBe(true);
  });

  it("gives the same samples every time", async () => {
    const [a, b] = await Promise.all([1, 2].map(() => renderNotes({ duration: 1, notes: [note] })));
    expect(a).toEqual(b);
  });

  it("explains invalid input and keeps working", async () => {
    const bad = renderNotes({ duration: 1, notes: [{ ...note, pitch: 200 }] });
    await expect(bad).rejects.toThrow(new EngineError("notes[0].pitch must be from 0 to 127"));
    await expect(renderNotes({ duration: 1, notes: [note] })).resolves.toBeDefined();
  });

  it("handles the longest track", async () => {
    const { left } = await renderNotes({ duration: 60, notes: [note] });
    expect(left.length).toBe(60 * 48000);
  });

  it("has no access to files, the network, the clock or random numbers", async () => {
    expect(WebAssembly.Module.imports(await loadEngine())).toEqual([]);
  });
});
