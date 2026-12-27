// Runs cargo through rustup, because another Rust on PATH (such as Homebrew's) has no WebAssembly support.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const home = path.join(homedir(), ".cargo", "bin", process.platform === "win32" ? "rustup.exe" : "rustup");

export function cargo(args, { flags = [], ...options } = {}) {
  const rustup = existsSync(home) ? home : "rustup";
  const found = spawnSync(rustup, ["which", "--toolchain", "stable", "cargo"], { encoding: "utf8" });
  if (found.error || found.status !== 0) throw new Error("Building needs rustup: https://rustup.rs");
  const bin = path.dirname(found.stdout.trim());
  // Put this toolchain first, so cargo also uses its rustc.
  const env = { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}` };
  if (flags.length) env.CARGO_ENCODED_RUSTFLAGS = flags.join("\x1f");
  const result = spawnSync(path.join(bin, "cargo"), args, { cwd: root, stdio: "inherit", env, ...options });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
  return result;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) cargo(process.argv.slice(2));
