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
    `import { readdirSync } from "node:fs";
import schema from "@flipbook-md/score/beats.schema.json" with { type: "json" };
import { version } from "@flipbook-md/score";
import { main } from "@flipbook-md/score/cli";
if (version !== ${JSON.stringify(version)}) throw new Error("Wrong version: " + version);
if (!schema.properties.beats) throw new Error("The schema is missing");
if (await main(["check", "first.score.yml"])) throw new Error("check failed");
if (await main(["export", "first.score.yml"])) throw new Error("export failed");
const files = readdirSync("build").sort().join();
if (files !== "beats.json,track.mid,track.wav") throw new Error("Wrong files: " + files);
`,
  );
  const installed = path.join(dir, "node_modules/@flipbook-md/score");
  for (const file of ["LICENSE", "THIRD-PARTY.md"]) readFileSync(path.join(installed, file));
  if (readFileSync(path.join(installed, "wasm/engine.wasm")).includes(homedir())) {
    throw new Error("The engine contains the path of your home folder");
  }
  copyFileSync(path.join(root, "examples/first.score.yml"), path.join(dir, "first.score.yml"));
  console.log(run(process.execPath, ["use.mjs"], dir));
} finally {
  rmSync(dir, { recursive: true, force: true });
}
