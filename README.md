# Flipbook Score

Music from mathematical rules for Flipbook.

**Status:** early development. Scores make notes and play them with four kinds of mathematical sound. Effects, mixing and the final export come next.

The engine is written in Rust and runs as WebAssembly. It has no access to files, the network, the clock or random numbers, and the same input always gives the same samples. See [engine speed](docs/engine-speed.md).

## Try it

```sh
flipbook score check examples/first.score.yml
flipbook score export examples/band.score.yml      # writes examples/build/preview.wav
```

A score has a seed, a length, a scale and up to 32 parts. Each part joins a rhythm rule with a melody rule:

| Rhythm      | What it does                                                      |
| ----------- | ----------------------------------------------------------------- |
| `euclidean` | Spreads `pulses` hits as evenly as possible over `steps`          |
| `steps`     | Plays a written `pattern`: `x` plays, `X` plays louder, `.` rests |

| Melody     | What it does                                                                  |
| ---------- | ----------------------------------------------------------------------------- |
| `markov`   | Chooses each note from the last one (`order: 1`) or the last two (`order: 2`) |
| `logistic` | Follows x → r·x·(1 − x): cycles for a lower `r`, chaos near 4                 |
| `lsystem`  | Grows a pattern from a grammar, so it repeats at every scale                  |
| `notes`    | Plays written notes in order                                                  |

The same seed always gives the same notes. Another seed gives other notes in the same scale. See the [example](examples/first.score.yml).

Each part can have its own sound, built from waves, springs or noise. See [sounds](docs/sounds.md).

## Develop

Needs Node 22 or newer and [rustup](https://rustup.rs).

```sh
npm install
npm run engine                              # builds wasm/engine.wasm
npm run lint && npm run lint:engine
npm run typecheck && npm test && npm run test:engine
npm run test:package                        # packs, installs in an empty folder and runs
npm run speed                               # compares WebAssembly and native Rust
```

The plan is in the `flipbook-plan` repo, starting at `stories/US-51`.
