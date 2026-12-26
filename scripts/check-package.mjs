// Installs the packed package in an empty folder and uses it, as a new user would.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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
    `import { renderNotes, version } from "@flipbook-md/score";
if (version !== ${JSON.stringify(version)}) throw new Error("Wrong version: " + version);
const { left } = await renderNotes({ duration: 1, notes: [{ time: 0, duration: 1, pitch: 69, velocity: 1 }] });
if (left.length !== 48000 || !left.some((v) => Math.abs(v) > 0.05)) throw new Error("No sound");
console.log("The installed package makes sound.");
`,
  );
  console.log(run(process.execPath, ["use.mjs"], dir));
} finally {
  rmSync(dir, { recursive: true, force: true });
}
