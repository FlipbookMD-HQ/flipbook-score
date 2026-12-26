# Flipbook Score

Music from mathematical rules for Flipbook.

**Status:** early development. The sound engine works; score files and the rhythm and melody rules come next.

The engine is written in Rust and runs as WebAssembly. It has no access to files, the network, the clock or random numbers, and the same input always gives the same samples. See [engine speed](docs/engine-speed.md).

## Develop

Needs Node 22 or newer and [rustup](https://rustup.rs).

```sh
npm install
npm run engine                              # builds wasm/engine.wasm
npm run lint && npm run lint:engine
npm run typecheck && npm test && npm run test:engine
npm run test:package                        # packs, installs in an empty folder and runs
npm run speed                               # compares WebAssembly, native Rust and JavaScript
```

The plan is in the `flipbook-plan` repo, starting at `stories/US-51`.
