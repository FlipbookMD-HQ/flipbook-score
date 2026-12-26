// Builds the engine as WebAssembly into wasm/engine.wasm.
import { copyFileSync, mkdirSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { cargo } from "./cargo.mjs";

const at = (file) => fileURLToPath(new URL(`../${file}`, import.meta.url));
cargo(["build", "--release", "--quiet", "--lib", "--target", "wasm32-unknown-unknown"]);
mkdirSync(at("wasm"), { recursive: true });
copyFileSync(at("target/wasm32-unknown-unknown/release/flipbook_score_engine.wasm"), at("wasm/engine.wasm"));
console.log(`wasm/engine.wasm: ${Math.round(statSync(at("wasm/engine.wasm")).size / 1024)} KB`);
