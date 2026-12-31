# Flipbook Score

Music from mathematical rules for Flipbook.

**Status:** early development. Scores make finished stereo tracks from rules, four kinds of mathematical sound and tempo changes. It exports audio, MIDI and a timing map for Flipbook Motion.

The engine is written in Rust and runs as WebAssembly. It has no access to files, the network, the clock or random numbers, and the same input always gives the same samples. See [engine speed](docs/engine-speed.md).

## Try it

Score runs through the `flipbook` command and needs Node.js 22 or newer:

```sh
npm install -g flipbook-md @flipbook-md/score
flipbook score new my-song                         # a short song that already plays
flipbook score export my-song                      # writes to my-song/build/
```

A score has a seed, a length of up to 300 seconds, a scale and up to 32 parts. Each part joins a rhythm rule with a melody rule:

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

A part can have its own `seed`, which changes only that part. Its random notes also depend on its `id`. Before you rename a part, add its old `id` as `seedName`, and the music stays the same. A copy with the same `seedName` plays the same notes.

Each part can have its own sound, built from waves, springs or noise. See [sounds](docs/sounds.md).

### Arrange a track

Beats follow the tempo, so every part stays together. [examples/track.score.yml](examples/track.score.yml) uses all of them.

- **Sections:** `from` and `to` say when a part starts and stops. A part without `to` plays until the track ends.
- **Mix:** `gain` is the volume, where 1 changes nothing. `pan` goes from -1, left, to 1, right.
- **Blocks:** `blocks: [{ from: 0, to: 16 }, { from: 24, to: 40 }]` lets a part rest and come back. Its rhythm and melody start again in every block, so it returns with the same phrase. Use it instead of `from` and `to`.
- **Effects:** `effects: [{ kind: echo, time: 0.75 }]` adds filters, echo and reverb to a part. See [effects](docs/effects.md).
- **Written notes:** `notes: [{ beat: 0, note: A4, length: 0.5 }]` replaces the rules of a part. See [notes](docs/notes.md).
- **Recordings:** `audio: { src: assets/voice.wav, at: 16 }` plays a WAV file as a part. See [recordings](docs/recordings.md).
- **Mute:** `mute: true` leaves a part out of all three exported files. A warning names it.
- **Tempo:** a list such as `[{ beat: 0, bpm: 100 }, { beat: 16, bpm: 124, curve: linear }]`. `linear` changes gradually from the tempo before it; `step`, the default, jumps.

Notes that still sound when the track ends are faded out, with a warning that names the parts. So are echoes and reverb.

### Export

`export` writes three files that belong together. If it fails or you cancel it, the earlier three stay as they were. A long song shows how far it is.

| File         | What it is for                                                                                                    |
| ------------ | ----------------------------------------------------------------------------------------------------------------- |
| `track.wav`  | The music: stereo, 48 kHz, 24-bit                                                                                 |
| `track.mid`  | The notes and tempo, to edit in other music tools. It has no sounds, volume or stereo position                    |
| `beats.json` | Beats, notes and energy in seconds, for Flipbook Motion. Its [schema](schema/beats.schema.json) is in the package |

MIDI has no gradual tempo changes, so they become many small steps.

### In a browser

`@flipbook-md/score/browser` reads and plays scores without Node or files. It blocks while it works, so use it in a worker:

```ts
import { createEngine } from "@flipbook-md/score/browser";

const engine = await createEngine(wasm); // the content of @flipbook-md/score/engine.wasm
const { score, issues } = engine.parse(text);
if (score) engine.renderSection(score, "lead", 0, 8 * 48_000); // 8 seconds in mono, before volume and position
```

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

## License

[MIT](LICENSE). Work by others that is included here: [THIRD-PARTY.md](THIRD-PARTY.md).
