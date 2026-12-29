import { defineConfig, type Options } from "tsup";

const shared: Options = { format: ["esm"], dts: true, sourcemap: true };

export default defineConfig([
  {
    ...shared,
    entry: { index: "src/index.ts", cli: "src/cli.ts" },
    platform: "node",
    target: "node22",
  },
  // Building for browsers fails when something here imports a Node module.
  { ...shared, entry: { browser: "src/browser.ts" }, platform: "browser", target: "es2022" },
]);
