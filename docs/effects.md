# Effects

A part can have up to four effects. They change its whole sound, in the order of the list:

```yaml
parts:
  - id: lead
    rhythm: { rule: euclidean, pulses: 3, steps: 8 }
    melody: { rule: markov }
    effects:
      - { kind: filter, type: low, cutoff: 1800, q: 0.7 }
      - { kind: echo, time: 0.75, feedback: 0.4, mix: 0.3 }
      - { kind: reverb, size: 0.6, mix: 0.25, bypass: true }
```

| Kind     | Field      | What it does                                                            | Values       | Default  |
| -------- | ---------- | ----------------------------------------------------------------------- | ------------ | -------- |
| `filter` | `type`     | Keeps `low`, `band` (middle) or `high` tones                            |              | `low`    |
|          | `cutoff`   | Where it starts to take tones away, in Hz                               | 20 to 20,000 | required |
|          | `q`        | How strongly it brings out the tones near `cutoff`                      | 0.1 to 20    | 0.7      |
| `echo`   | `time`     | Beats until the sound comes back                                        | 0.05 to 4    | required |
|          | `feedback` | How much of each echo comes back again                                  | 0 to 0.9     | 0.4      |
|          | `mix`      | From only the sound itself to only the echo                             | 0 to 1       | 0.3      |
| `reverb` | `size`     | How long the room sounds: from about 0.3 seconds to 6, to fall by 60 dB | 0 to 1       | 0.5      |
|          | `mix`      | From only the sound itself to only the room                             | 0 to 1       | 0.3      |

`bypass: true` skips an effect and keeps its settings.

- **Order matters.** A filter before an echo makes every echo duller. A filter after it also changes the sound itself.
- **Echoes follow the tempo.** While the tempo changes, an echo still lands on its beat, so its pitch bends for a moment, as on a tape.
- **At the end of the track,** a part with effects fades out in 0.3 seconds. A warning names the part when its echo or reverb would still be heard.
- Energy in `beats.json` includes the effects. Notes and MIDI do not change.
