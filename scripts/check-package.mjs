// Installs the packed package in an empty folder and uses it, as a new user would.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const { version } = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8"));
const dir = mkdtempSync(path.join(tmpdir(), "score-package-"));
const run = (command, args, cwd) =>
  execFileSync(command, args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
try {
  run("npm", ["pack", "--pack-destination", dir], root);
  writeFileSync(path.join(dir, "package.json"), '{"private":true}\n');
  run("npm", ["install", "--no-audit", "--no-fund", `./flipbook-md-score-${version}.tgz`], dir);
  writeFileSync(
    path.join(dir, "use.mjs"),
    `import { readdirSync, readFileSync } from "node:fs";
import { createEngine, readWav } from "@flipbook-md/score/browser";
import schema from "@flipbook-md/score/beats.schema.json" with { type: "json" };
import { version } from "@flipbook-md/score";
import { main } from "@flipbook-md/score/cli";
if (version !== ${JSON.stringify(version)}) throw new Error("Wrong version: " + version);
if (!schema.properties.beats) throw new Error("The schema is missing");
if (await main(["check", "first.score.yml"])) throw new Error("check failed");
if (await main(["export", "first.score.yml"])) throw new Error("export failed");
const files = readdirSync("build").sort().join();
const wasm = readFileSync(new URL(import.meta.resolve("@flipbook-md/score/engine.wasm")));
const engine = await createEngine(wasm);
const { score } = engine.parse(readFileSync("first.score.yml", "utf8"));
if (!engine.renderSection(score, "lead", 0, 48000).samples.some((v) => v)) throw new Error("The browser entry is silent");
// Written notes, effects and a recording together, which is the track that was just exported.
if (await main(["check", "all.score.yml"])) throw new Error("all.score.yml has a mistake");
const all = engine.parse(readFileSync("all.score.yml", "utf8")).score;
const { samples } = readWav(readFileSync("build/track.wav"));
const range = engine.audioRange(all, "voice", 0, 48000);
const voice = engine.renderSection(all, "voice", 0, 48000, samples.subarray(range.from, range.to));
if (!voice.samples.some((v) => v)) throw new Error("The recording is silent");
if (engine.plan(all).notes.length !== 2) throw new Error("The written notes are missing");
if (await main(["new", "song"])) throw new Error("new failed");
if (await main(["check", "song"])) throw new Error("The new song has a mistake");
if (files !== "beats.json,track.mid,track.wav") throw new Error("Wrong files: " + files);
`,
  );
  const installed = path.join(dir, "node_modules/@flipbook-md/score");
  for (const file of ["LICENSE", "THIRD-PARTY.md"]) readFileSync(path.join(installed, file));
  if (readFileSync(path.join(installed, "wasm/engine.wasm")).includes(homedir())) {
    throw new Error("The engine contains the path of your home folder");
  }
  copyFileSync(path.join(root, "examples/first.score.yml"), path.join(dir, "first.score.yml"));
  writeFileSync(
    path.join(dir, "all.score.yml"),
    `version: 1
seed: 1
duration: 4
scale: { root: A3, mode: minor }
parts:
  - id: lead
    notes: [{ beat: 0, note: A4, length: 1 }, { beat: 1, note: Bb4, length: 0.5, strength: 0.4 }]
    effects: [{ kind: echo, time: 0.5 }]
  - id: voice
    audio: { src: build/track.wav, at: 1, from: 0.5, to: 1.5 }
`,
  );
  console.log(run(process.execPath, ["use.mjs"], dir));
} finally {
  rmSync(dir, { recursive: true, force: true });
}
