import { promises as fs } from "node:fs";
import path from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { createEngine, type Engine, parseScore, type Score } from "../src/browser.js";
import { loadScore, renderScore, ScoreError } from "../src/index.js";
import { folder, yaml } from "./helpers.js";

const at = (file: string) => new URL(`../${file}`, import.meta.url);
let engine: Engine;
beforeAll(async () => {
  engine = await createEngine(await fs.readFile(at("wasm/engine.wasm")));
});
const read = (text: string): Score => {
  const { score, issues } = engine.parse(text);
  expect(issues).toEqual([]);
  return score!;
};

describe("the browser entry", () => {
  it.each(["starter/track", "examples/first", "examples/band", "examples/track"])(
    "reads %s like the command line",
    async (name) => {
      const file = at(`${name}.score.yml`);
      const text = await fs.readFile(file, "utf8");
      const { score } = await loadScore(file.pathname);
      expect(read(text)).toEqual(score);
      expect(parseScore(text)).toEqual({ score, issues: [] });
    },
  );

  it.each([
    ["a wrong value", yaml({ duration: "61" })],
    ["several mistakes", yaml({ head: "sede: 1", scale: "{ root: H2, mode: minr }" })],
    ["a broken formula", yaml({ head: 'sounds: { x: { kind: fm, ratio: 1, index: "2 *" } }' })],
    ["broken YAML", "version: [1"],
    ["a newer version", "version: 2"],
    ["repeated aliases", `a: &a [x, x]\nb: &b [${"*a, ".repeat(60)}]\nc: [${"*b, ".repeat(60)}]`],
    ["too much text", `# ${"é".repeat(600_000)}\n${yaml()}`],
  ])("explains %s like the command line", async (_name, text) => {
    const file = path.join(await folder({ "a.score.yml": text }), "a.score.yml");
    const error = (await loadScore(file).catch((e: unknown) => e)) as ScoreError;
    expect(error).toBeInstanceOf(ScoreError);
    expect(error.issues.length).toBeGreaterThan(0);
    expect(engine.parse(text, "a.score.yml")).toEqual({ score: null, issues: error.issues });
  });

  it("leaves formulas to the engine when it reads without one", () => {
    const text = yaml({ head: 'sounds: { x: { kind: fm, ratio: 1, index: "2 *" } }' });
    expect(parseScore(text).score).not.toBeNull();
  });

  it("plans the notes that the track has", async () => {
    const score = read(await fs.readFile(at("examples/track.score.yml"), "utf8"));
    const { timing } = await renderScore(score);
    const plan = engine.plan(score);
    expect(plan.notes.map((note) => [note.part, note.pitch])).toEqual(
      timing.notes.map((note) => [note.part, note.pitch]),
    );
    expect(plan.beatTimes).toHaveLength(timing.beats.length);
    expect(plan.endBeat).toBeGreaterThan(plan.beatTimes.length - 1);
  });

  // Studio mixes parts like this. The browser's volume and pan are the same curves.
  it.each(["starter/track", "examples/first", "examples/band", "examples/track"])(
    "plays parts of %s that add up to the track",
    async (name) => {
      const score = read(await fs.readFile(at(`${name}.score.yml`), "utf8"));
      const track = await renderScore(score);
      const left = new Float64Array(track.left.length);
      const right = new Float64Array(track.left.length);
      for (const part of score.parts) {
        const samples = engine.renderPart(score, part.id);
        expect(samples).toHaveLength(left.length);
        const angle = ((part.pan + 1) * Math.PI) / 4;
        const [l, r] = [Math.cos(angle), Math.sin(angle)].map((v) => v * Math.SQRT2 * part.gain);
        for (let i = 0; i < samples.length; i++) {
          left[i]! += samples[i]! * l!;
          right[i]! += samples[i]! * r!;
        }
      }
      const loudest = [left, right].reduce(
        (max, side) => side.reduce((m, v) => Math.max(m, Math.abs(v)), max),
        0,
      );
      const gain = Math.min(1, 0.98 / loudest);
      let difference = 0;
      for (let i = 0; i < left.length; i++) {
        difference = Math.max(difference, Math.abs(left[i]! * gain - track.left[i]!));
        difference = Math.max(difference, Math.abs(right[i]! * gain - track.right[i]!));
      }
      expect(20 * Math.log10(difference)).toBeLessThan(-120);
    },
  );

  it("plays one note", () => {
    const note = engine.renderNote(read(yaml()), "basic", { pitch: 60, velocity: 0.8, duration: 0.5 });
    expect(note.length / 48_000).toBeCloseTo(0.53);
    expect(note.some((v) => Math.abs(v) > 0.01)).toBe(true);
  });

  it("explains what cannot be played", () => {
    const zero = read(
      yaml({ head: 'sounds: { x: { kind: fm, ratio: 1, index: "1 / t" } }' }).replace(
        "- id: lead",
        "- id: lead\n    sound: x",
      ),
    );
    expect(() => engine.renderPart(zero, "lead")).toThrow(/FORMULA_INVALID/);
    expect(() => engine.renderPart(zero, "bass")).toThrow(/does not exist/);
    const heavy = `{ kind: additive, partials: [${"1, ".repeat(32)}], envelope: { release: 5 } }`;
    const score = yaml({
      head: `sounds: { basic: ${heavy} }`,
      duration: "60",
      rhythm: "{ rule: steps, pattern: x, step: 0.0625 }",
    });
    expect(() => engine.plan(read(score))).toThrow(/too heavy/);
  });
});
