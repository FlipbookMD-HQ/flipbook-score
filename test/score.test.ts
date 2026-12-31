import { promises as fs } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { loadScore, ScoreError } from "../src/index.js";
import { NO_RULES, parseNote } from "../src/parse.js";
import { folder, yaml } from "./helpers.js";

const load = async (text: string) =>
  loadScore(path.join(await folder({ "a.score.yml": text }), "a.score.yml"));
const issues = async (text: string) => {
  const error = await load(text).then(
    () => null,
    (e: unknown) => e,
  );
  expect(error).toBeInstanceOf(ScoreError);
  return (error as ScoreError).issues;
};

describe("score files", () => {
  it("fills in defaults", async () => {
    const { score, file } = await load(yaml());
    expect(file).toBe("a.score.yml");
    expect(score).toEqual({
      seed: 7,
      duration: 2,
      beatsPerBar: 4,
      tempo: [{ beat: 0, bpm: 120, curve: "step" }],
      scale: { root: 57, mode: "minor_pentatonic" },
      sounds: { basic: expect.objectContaining({ kind: "additive" }) },
      parts: [
        {
          id: "lead",
          sound: "basic",
          rhythm: { rule: "euclidean", pulses: 5, steps: 16, rotate: 0, step: 0.25, gate: 0.9, chance: 1 },
          melody: { rule: "markov", order: 1, octaves: 2, octave: 0 },
          from: 0,
          gain: 1,
          pan: 0,
        },
      ],
    });
  });

  it.each([
    ["steps", { rhythm: '{ rule: steps, pattern: "x..X", step: 0.5, gate: 0.5, chance: 0.5 }' }],
    ["logistic", { melody: "{ rule: logistic, r: 3.7 }" }],
    ["lsystem", { melody: "{ rule: lsystem, axiom: A, grammar: { A: A+B, B: A-- }, iterations: 3 }" }],
    ["notes", { melody: "{ rule: notes, notes: [A3, C#4, Bb2] }" }],
  ])("reads the %s rule", async (_name, change) => {
    await expect(load(yaml(change))).resolves.toBeDefined();
  });

  it("names notes", () => {
    expect(["A4", "C4", "C#4", "Db4", "Cb4", "B3", "C-1", "G9"].map(parseNote)).toEqual([
      69, 60, 61, 61, 59, 59, 0, 127,
    ]);
    expect(["H2", "A", "a4", "G#9", "Cb-1", "A10", 4, null].map(parseNote)).toEqual(Array(8).fill(null));
  });

  it("reports every mistake together, with line, field and fix", async () => {
    const found = await issues(
      yaml({ head: "sede: 1", rhythm: "{ rule: euclidean, pulses: 17, steps: 16 }", duration: "301" }),
    );
    expect(found).toEqual([
      expect.objectContaining({ path: "sede", line: 5, hint: 'Did you mean "seed"?' }),
      expect.objectContaining({ path: "duration", line: 3, hint: expect.stringContaining("at most 300") }),
      expect.objectContaining({
        path: "parts[0].rhythm.pulses",
        hint: expect.stringContaining("at most 16"),
      }),
    ]);
    expect(found.every((issue) => issue.code === "SCORE_INVALID" && issue.file === "a.score.yml")).toBe(true);
  });

  it.each([
    ["an unknown rule", { rhythm: "{ rule: euclidian, pulses: 3, steps: 8 }" }, "rhythm.rule", '"euclidean"'],
    ["a missing rhythm field", { rhythm: "{ rule: euclidean, steps: 8 }" }, "rhythm.pulses", "whole number"],
    [
      "a field of another rule",
      { rhythm: "{ rule: steps, pattern: x, pulses: 3 }" },
      "rhythm.pulses",
      "Use one of",
    ],
    ["a bad pattern", { rhythm: "{ rule: steps, pattern: x-x }" }, "rhythm.pattern", "x to play"],
    ["a chance above 1", { rhythm: "{ rule: steps, pattern: x, chance: 2 }" }, "rhythm.chance", "at most 1"],
    ["too many octaves", { melody: "{ rule: markov, octaves: 5 }" }, "melody.octaves", "at most 4"],
    ["r outside its range", { melody: "{ rule: logistic, r: 4.1 }" }, "melody.r", "at most 4"],
    ["a wrong symbol", { melody: "{ rule: lsystem, axiom: A1, grammar: {} }" }, "melody.axiom", "+ to go up"],
    [
      "a wrong grammar key",
      { melody: "{ rule: lsystem, axiom: A, grammar: { AB: A } }" },
      "melody.grammar.AB",
      "Use",
    ],
    ["a missing grammar", { melody: "{ rule: lsystem, axiom: A }" }, "melody.grammar", "Add what"],
    ["a wrong note", { melody: "{ rule: notes, notes: [A3, H3] }" }, "melody.notes[1]", "such as A2"],
    ["no notes", { melody: "{ rule: notes, notes: [] }" }, "melody.notes", "Add notes"],
  ])("explains %s", async (_name, change, at, hint) => {
    const [issue] = await issues(yaml(change));
    expect(issue).toMatchObject({ code: "SCORE_INVALID", path: `parts[0].${at}` });
    expect(issue?.line).toBeGreaterThan(5);
    if (at !== "melody.grammar.AB") expect(issue?.hint).toContain(hint);
  });

  it.each([
    ["an unknown scale", { scale: "{ root: A3, mode: minr }" }, "scale.mode", '"minor"'],
    ["a wrong root", { scale: "{ root: X3, mode: minor }" }, "scale.root", "such as A2"],
    ["no duration", { duration: "" }, "duration", "more than 0"],
    ["a tempo that is too fast", { head: "tempo: [{ beat: 0, bpm: 301 }]" }, "tempo[0].bpm", "at most 300"],
    [
      "a tempo out of order",
      { head: "tempo: [{ beat: 0, bpm: 90 }, { beat: 0, bpm: 95 }]" },
      "tempo[1].beat",
      "after 0",
    ],
    ["a late first tempo", { head: "tempo: [{ beat: 2, bpm: 90 }]" }, "tempo[0].beat", "beat: 0"],
    [
      "a curve with no start",
      { head: "tempo: [{ bpm: 90, curve: linear }]" },
      "tempo[0].curve",
      "next tempo",
    ],
    [
      "a wrong curve",
      { head: "tempo: [{ bpm: 90 }, { beat: 4, bpm: 95, curve: line }]" },
      "tempo[1].curve",
      '"linear"',
    ],
  ])("explains %s", async (_name, change, at, hint) => {
    const [issue] = await issues(yaml(change));
    expect(issue).toMatchObject({ code: "SCORE_INVALID", path: at });
    expect(issue?.hint).toContain(hint);
  });

  it("reads tempo changes, sections, gain and pan", async () => {
    const text = yaml({ head: "tempo: [{ bpm: 90 }, { beat: 4, bpm: 120, curve: linear }]" });
    const { score } = await load(`${text}    from: 2\n    to: 6.5\n    gain: 0.5\n    pan: -1\n`);
    expect(score.tempo[1]).toEqual({ beat: 4, bpm: 120, curve: "linear" });
    expect(score.parts[0]).toMatchObject({ from: 2, to: 6.5, gain: 0.5, pan: -1 });
  });

  it.each([
    ["to", "from: 4\n    to: 4", "more than 4"],
    ["from", "from: -1", "at least 0"],
    ["gain", "gain: 5", "at most 4"],
    ["pan", "pan: 1.5", "at most 1"],
  ])("explains a wrong %s", async (field, lines, hint) => {
    const found = await issues(`${yaml()}    ${lines}\n`);
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ path: `parts[0].${field}`, hint: expect.stringContaining(hint) });
  });

  it("reads a part's seed, blocks and mute", async () => {
    const lines =
      "seed: 0\n    seedName: old name\n    mute: true\n    blocks: [{ from: 1, to: 4 }, { from: 4, to: 9.5 }]";
    const { score } = await load(`${yaml()}    ${lines}\n`);
    expect(score.parts[0]).toMatchObject({
      ...{ seed: 0, seedName: "old name", mute: true, from: 1, to: 9.5 },
      blocks: [
        { from: 1, to: 4 },
        { from: 4, to: 9.5 },
      ],
    });
    const plain = (await load(`${yaml()}    mute: false\n`)).score.parts[0]!;
    for (const field of ["seed", "seedName", "mute", "blocks"]) expect(plain).not.toHaveProperty(field);
  });

  it.each([
    ["seed", "seed: 1.5", "whole number"],
    ["seedName", 'seedName: ""', "1 to 64 characters"],
    ["mute", "mute: yes please", "true or false"],
    ["blocks", "blocks: []", "from: 0, to: 16"],
    ["blocks", "blocks: 4", "dash"],
    ["blocks", `blocks: [${"{ from: 0, to: 1 }, ".repeat(65)}]`, "at most 64"],
    ["blocks[0].to", "blocks: [{ from: 4 }]", "more than 4"],
    ["blocks[0].to", "blocks: [{ from: 4, to: 2 }]", "more than 4"],
    ["blocks[1].from", "blocks: [{ from: 0, to: 4 }, { from: 3, to: 8 }]", "ends at beat 4"],
    ["blocks[1].from", "blocks: [{ from: 8, to: 9 }, { from: 0, to: 4 }]", "ends at beat 9"],
    ["from", "from: 0\n    blocks: [{ from: 0, to: 4 }]", "remove the blocks"],
    ["to", "to: 4\n    blocks: [{ from: 0, to: 4 }]", "remove the blocks"],
  ])("explains a wrong %s in %j", async (field, lines, hint) => {
    const found = await issues(`${yaml()}    ${lines}\n`);
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ path: `parts[0].${field}`, hint: expect.stringContaining(hint) });
  });

  it("reads written notes, with or without rules to return to", async () => {
    const notes =
      "notes: [{ beat: 0, note: A4, length: 0.5 }, { beat: 1.5, note: Bb3, length: 1, strength: 0.6 }]";
    const wanted = [
      { beat: 0, pitch: 69, length: 0.5, strength: 0.8 },
      { beat: 1.5, pitch: 58, length: 1, strength: 0.6 },
    ];
    const { score } = await load(`${yaml()}    ${notes}\n`);
    expect(score.parts[0]!.notes).toEqual(wanted);
    expect(score.parts[0]!.rhythm).toMatchObject({ pulses: 5 });
    const alone = yaml().replace(/ {4}rhythm[^]*$/, `    ${notes}\n`);
    expect((await load(alone)).score.parts[0]).toMatchObject({ notes: wanted, ...NO_RULES });
    expect((await load(`${yaml()}    notes: []\n`)).score.parts[0]!.notes).toEqual([]);
    expect((await load(yaml())).score.parts[0]).not.toHaveProperty("notes");
  });

  it.each([
    ["notes", "notes: 4", "dash"],
    ["notes", `notes: [${"{ beat: 0, note: A4, length: 1 }, ".repeat(4001)}]`, "at most 4000"],
    ["notes[0].beat", "notes: [{ note: A4, length: 1 }]", "0"],
    ["notes[0].beat", "notes: [{ beat: -1, note: A4, length: 1 }]", "0"],
    ["notes[0].note", "notes: [{ beat: 0, length: 1 }]", "octave"],
    ["notes[0].note", "notes: [{ beat: 0, note: H4, length: 1 }]", "octave"],
    ["notes[0].length", "notes: [{ beat: 0, note: A4 }]", "more than 0"],
    ["notes[0].length", "notes: [{ beat: 0, note: A4, length: 0 }]", "more than 0"],
    ["notes[0].strength", "notes: [{ beat: 0, note: A4, length: 1, strength: 2 }]", "1"],
    ["notes[0].pitch", "notes: [{ beat: 0, note: A4, length: 1, pitch: 3 }]", ""],
  ])("explains wrong written %s in %.60j", async (field, lines, hint) => {
    const found = await issues(`${yaml()}    ${lines}\n`);
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ path: `parts[0].${field}`, hint: expect.stringContaining(hint) });
  });

  it("reads a part's effects in order, with defaults", async () => {
    const effects = (list: string) => load(yaml().replace("- id: lead", `- id: lead\n    effects: ${list}`));
    const { score } = await effects(
      "[{ kind: echo, time: 0.75 }, { kind: filter, cutoff: 900 }, { kind: reverb, bypass: true }]",
    );
    expect(score.parts[0]!.effects).toEqual([
      { kind: "echo", time: 0.75, feedback: 0.4, mix: 0.3 },
      { kind: "filter", type: "low", cutoff: 900, q: 0.7 },
      { kind: "reverb", size: 0.5, mix: 0.3, bypass: true },
    ]);
    expect((await effects("[]")).score.parts[0]).not.toHaveProperty("effects");
  });

  it("explains mistakes in effects", async () => {
    const found = async (list: string) =>
      (await issues(yaml().replace("- id: lead", `- id: lead\n    effects: ${list}`))).map(
        (issue) => issue.path,
      );
    expect(
      await found(
        "[{ kind: echo, time: 5, feedback: 0.95 }, { kind: filter, q: 0 }, { kind: hall }, { kind: reverb, cutoff: 9 }]",
      ),
    ).toEqual([
      "parts[0].effects[0].time",
      "parts[0].effects[0].feedback",
      "parts[0].effects[1].cutoff",
      "parts[0].effects[1].q",
      "parts[0].effects[2].kind",
      "parts[0].effects[3].cutoff",
    ]);
    expect(await found(`[${"{ kind: reverb }, ".repeat(5)}]`)).toEqual(["parts[0].effects"]);
    expect(await found("{ kind: reverb }")).toEqual(["parts[0].effects"]);
  });

  it("enforces ids and the number of parts", async () => {
    const part = (id: string) =>
      `  - { id: ${id}, rhythm: { rule: steps, pattern: x }, melody: { rule: markov } }\n`;
    const head = "version: 1\nseed: 1\nduration: 1\nscale: { root: A3, mode: minor }\nparts:";
    expect((await issues(`${head}\n${part("a")}${part("a")}`))[0]?.path).toBe("parts[1].id");
    expect((await issues(`${head}\n${part("1a")}`))[0]?.path).toBe("parts[0].id");
    expect((await issues(`${head} []\n`))[0]?.message).toContain("no parts");
    const many = Array.from({ length: 33 }, (_, i) => part(`p${i}`)).join("");
    expect((await issues(`${head}\n${many}`))[0]?.message).toContain("too many");
  });

  it("refuses a newer version and unreadable files", async () => {
    expect((await issues("version: 2\n"))[0]?.code).toBe("VERSION_UNSUPPORTED");
    for (const text of ["", "- a\n", "a: [1", "version: 1\nversion: 1\n"]) {
      expect((await issues(text))[0]?.code).toBe("SCORE_INVALID");
    }
  });
});

describe("sounds", () => {
  const sounds = (recipe: string) => yaml({ head: `sounds:\n  bell: ${recipe}` });

  it("fills in defaults and keeps formulas as text", async () => {
    const { score } = await load(sounds('{ kind: fm, ratio: 2, index: "4 * exp(-3 * t)", pitch: 12 }'));
    expect(score.sounds.bell).toEqual({
      kind: "fm",
      ratio: 2,
      index: "4 * exp(-3 * t)",
      pitch: 12,
      envelope: { attack: 0.005, decay: 0, sustain: 1, release: 0.05 },
    });
    const noise = (await load(sounds("{ kind: noise }"))).score.sounds.bell;
    expect(noise).toMatchObject({ filter: "band", cutoff: "freq", q: 1 });
  });

  it("reports every broken formula with its line, field and position", async () => {
    const text = sounds('\n    kind: additive\n    partials: [1, 2t, "exp(-t"]\n    pitch: foo');
    const [first, second, third, ...rest] = await issues(text);
    const [pitch, ...partials] = [first, second, third].sort((a, b) => b!.path!.localeCompare(a!.path!));
    expect(rest).toEqual([]);
    expect(pitch).toMatchObject({ code: "FORMULA_INVALID", path: "sounds.bell.pitch", line: 9 });
    expect(pitch?.message).toContain('"foo" at character 1');
    expect(partials.map((issue) => issue?.path).sort()).toEqual([
      "sounds.bell.partials[1]",
      "sounds.bell.partials[2]",
    ]);
    expect(partials.every((issue) => issue?.code === "FORMULA_INVALID" && issue.line === 8)).toBe(true);
  });

  it.each([
    ["an unknown kind", "{ kind: fn, ratio: 2, index: 1 }", "kind", '"fm"'],
    ["a field of another kind", "{ kind: fm, ratio: 2, index: 1, q: 1 }", "q", "Use one of"],
    ["a missing index", "{ kind: fm, ratio: 2 }", "index", "a formula such as"],
    ["a number out of range", "{ kind: fm, ratio: 2, index: 200 }", "index", "from -100 to 100"],
    ["a value of the wrong type", "{ kind: fm, ratio: 2, index: [1] }", "index", "a formula such as"],
    ["no partials", "{ kind: additive, partials: [] }", "partials", "a list such as"],
    ["a wrong mode", "{ kind: resonator, modes: [1, 0], decay: 1 }", "modes[1]", "from 0.1 to 64"],
    ["a wrong filter", "{ kind: noise, filter: hihg }", "filter", '"high"'],
    ["a wrong envelope", "{ kind: noise, envelope: { sustain: 2 } }", "envelope.sustain", "at most 1"],
  ])("explains %s", async (_name, recipe, at, hint) => {
    const found = await issues(sounds(recipe));
    expect(found).toHaveLength(1);
    expect(found[0]).toMatchObject({ code: "SCORE_INVALID", path: `sounds.bell.${at}`, line: 6 });
    expect(found[0]?.hint).toContain(hint);
  });

  it("checks names and links", async () => {
    const text = yaml({ head: "sounds: { bell: { kind: noise } }" });
    const linked = (name: string) => text.replace("- id: lead", `- id: lead\n    sound: ${name}`);
    expect((await load(linked("bell"))).score.parts[0]?.sound).toBe("bell");
    expect((await issues(linked("bel")))[0]).toMatchObject({
      path: "parts[0].sound",
      hint: 'Did you mean "bell"?',
    });
    // A broken sound is reported once, not also as missing.
    expect(await issues(linked("bell").replace("kind: noise", "kind: nose"))).toHaveLength(1);
    expect((await issues(yaml({ head: "sounds: { 1a: { kind: noise } }" })))[0]?.path).toBe("sounds.1a");
    expect((await issues(yaml({ head: "sounds: { __proto__: { kind: noise } }" })))[0]?.message).toContain(
      "name",
    );
    expect((await issues(yaml({ head: "sounds: [1]" })))[0]?.path).toBe("sounds");
  });
});

describe("projects", () => {
  const project = (score: string) =>
    folder({ "project.yml": `version: 1\ntitle: x\n${score}`, "a.score.yml": yaml() });

  it("finds the score named by the project", async () => {
    const dir = await project("score: a.score.yml\n");
    expect(await loadScore(dir)).toMatchObject({ root: dir, file: "a.score.yml" });
  });

  it.each([
    ["no score", "", "PROJECT_INVALID"],
    ["a wrong file type", "score: a.yml\n", "PROJECT_INVALID"],
    ["a missing file", "score: b.score.yml\n", "ASSET_MISSING"],
    ["a file outside", "score: ../b.score.yml\n", "PATH_OUTSIDE_PROJECT"],
  ])("explains %s", async (_name, text, code) => {
    await expect(loadScore(await project(text))).rejects.toMatchObject({ issues: [{ code }] });
  });

  it("does not follow a link out of the project", async () => {
    const dir = await project("score: link.score.yml\n");
    const outside = await folder({ "b.score.yml": yaml() });
    await fs.symlink(path.join(outside, "b.score.yml"), path.join(dir, "link.score.yml"));
    await expect(loadScore(dir)).rejects.toMatchObject({ issues: [{ code: "PATH_OUTSIDE_PROJECT" }] });
  });
});
