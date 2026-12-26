# Engine speed

Measured on 2026-12-26 with `npm run speed`: the same 960 notes, 15 seconds of audio, 9 runs each. Two full measurements agreed within 3%.

Apple M1 Pro, Node 26.15.1, Rust 1.89:

| Build               | Median | Fastest | Slowest | Against native |
| ------------------- | ------ | ------- | ------- | -------------- |
| Native Rust         | 326 ms | 325 ms  | 379 ms  | 1.00x          |
| WebAssembly in Node | 474 ms | 473 ms  | 809 ms  | 1.45x          |
| Plain JavaScript    | 607 ms | 577 ms  | 631 ms  | 1.86x          |

- WebAssembly made the track about 32 times faster than it plays.
- Native and WebAssembly samples are identical, bit for bit.
- The slowest WebAssembly run was much slower in both measurements. Only the range is recorded, so the cause is not confirmed; a likely one is Node optimizing the code during the first run.

## What made the difference

The first version used the general sine from `libm`. All builds were slower, and WebAssembly was no faster than JavaScript:

| Build               | Median with `libm` sine | Median now |
| ------------------- | ----------------------- | ---------- |
| Native Rust         | 1184 ms                 | 326 ms     |
| WebAssembly in Node | 1797 ms                 | 474 ms     |
| Plain JavaScript    | 1807 ms                 | 607 ms     |

All three now use the same short sine series on blocks of samples, and the WebAssembly build uses vector instructions. The method matters more than the language: JavaScript is about 1.3 times slower than WebAssembly here.

## Limits of this test

One basic sound with six partials, on one computer. Measure again when US-52 adds the real sound types.

## With rhythm and melody rules

Measured again after the engine learned to read scores and make its own notes (US-51). `npm run speed` now uses 16 parts, 480 notes and 15 seconds of audio, so these times cannot be compared with the tables above. The JavaScript version only makes the sound; the other two also make the notes.

| Build               | Median | Fastest | Slowest | Against native |
| ------------------- | ------ | ------- | ------- | -------------- |
| Native Rust         | 146 ms | 146 ms  | 193 ms  | 1.00x          |
| WebAssembly in Node | 237 ms | 236 ms  | 406 ms  | 1.62x          |
| Plain JavaScript    | 299 ms | 290 ms  | 324 ms  | 2.04x          |

## With the four sound types

Measured after US-52. `npm run speed` now plays 480 notes, a quarter with each kind of sound, with formulas and longer releases. It no longer includes JavaScript, because the choice of Rust is settled.

| Build               | Median | Fastest | Slowest | Against native |
| ------------------- | ------ | ------- | ------- | -------------- |
| Native Rust         | 217 ms | 216 ms  | 254 ms  | 1.00x          |
| WebAssembly in Node | 371 ms | 370 ms  | 526 ms  | 1.71x          |

WebAssembly still makes this track about 40 times faster than it plays.
