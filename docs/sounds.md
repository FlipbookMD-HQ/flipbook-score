# Sounds

Name each sound under `sounds`, then use the name in a part. A part without a sound uses a simple plucked one called `basic`.

```yaml
sounds:
  bell: { kind: fm, ratio: 3.5, index: "5 * exp(-4 * t)", envelope: { decay: 2, sustain: 0 } }
parts:
  - { id: lead, sound: bell, rhythm: { rule: euclidean, pulses: 3, steps: 8 }, melody: { rule: markov } }
```

## Kinds

| Kind        | The mathematics                 | Fields                                                                                                   |
| ----------- | ------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `additive`  | A Fourier series                | `partials`: 1 to 32 strengths, for the note's frequency times 1, 2, 3 and so on                          |
| `fm`        | One wave bends another          | `ratio`: speed of the bending wave; `index`: how far it bends                                            |
| `resonator` | Damped springs, each hit once   | `modes`: 1 to 32 speeds, relative to the note; `decay`: seconds until the first mode has fallen by 60 dB |
| `noise`     | Random samples through a filter | `filter`: `low`, `band` (default) or `high`; `cutoff`: Hz, `freq` by default; `q`: how narrow, 0.5 to 50 |

Every kind can also have:

- `pitch`: semitones added to the note. `"30 * exp(-35 * t)"` turns a sine wave into a kick drum.
- `envelope`: `attack`, `decay` and `release` in seconds, and a `sustain` level from 0 to 1.

## Formulas

`partials`, `index`, `cutoff` and `pitch` accept a number or a formula.

- **Names:** `t` (seconds since the note began), `beat` (beats since the track began), `freq` (Hz) and `velocity` (0 to 1).
- **Operators:** `+ - * / ^` and parentheses. `-t ^ 2` means `-(t ^ 2)`.
- **Functions:** `sin cos exp log abs` with one value, `min max` with two. Angles are in radians.

A formula can only calculate; it never runs code. It is worked out 750 times per second, with a straight line in between. A formula that divides by zero, or gives a value that is too large, stops the export and says when it happened.

## Good to know

- Tones above 24 kHz are left out, because digital sound would turn them into false tones.
- A mix that is too loud is turned down as a whole, with a warning. It is never distorted.
- `flipbook score check` plays the whole score without saving it, so it also finds mistakes that only happen during a note.

Hear one example of each kind in [examples/sounds](../examples/sounds), and all of them together in [examples/band.score.yml](../examples/band.score.yml).
