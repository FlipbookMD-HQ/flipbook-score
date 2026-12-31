# Notes written by hand

A part can have its own list of notes. They replace its rhythm, its melody and its blocks.

```yaml
parts:
  - id: lead
    sound: bell
    rhythm: { rule: euclidean, pulses: 5, steps: 16 } # not used while there are notes
    melody: { rule: markov }
    notes:
      - { beat: 0, note: A4, length: 0.5 }
      - { beat: 1.5, note: C5, length: 1, strength: 0.6 }
```

| Field      | What it does                                    | Values                       | Default  |
| ---------- | ----------------------------------------------- | ---------------------------- | -------- |
| `beat`     | Where the note starts, from the start of a song | 0 to 1500                    | required |
| `note`     | A note and its octave, also outside the scale   | `C-1` to `G9`, such as `Bb3` | required |
| `length`   | Beats until the note is released                | More than 0, up to 1500      | required |
| `strength` | How hard it is played                           | 0 to 1                       | 0.8      |

- A part can have up to 4,000 notes. They may overlap, also with the same pitch.
- Beats follow the tempo, so the notes stay on their beats when the tempo changes.
- Notes after the end of the song are not heard, and `flipbook score export` says how many there are.
- Remove `notes` to go back to the rules. A part that has only `notes` can leave out `rhythm` and `melody`.
- An empty list, `notes: []`, is a silent part.
- In the MIDI file, a note ends when the next one with the same pitch starts, because MIDI cannot tell them apart.
