# Recordings

A part can play a recording, such as a voice, instead of notes.

```yaml
parts:
  - id: voice
    audio: { src: assets/voice.wav, at: 16, from: 0.4, to: 12.8 }
    gain: 0.9
```

| Field  | What it does                         | Values                    | Default             |
| ------ | ------------------------------------ | ------------------------- | ------------------- |
| `src`  | The WAV file                         | A path in the project     | required            |
| `at`   | The beat of the song where it starts | 0 to 1500                 | required            |
| `from` | Where to start in the file           | Seconds, up to 300        | 0                   |
| `to`   | Where to stop in the file            | Seconds, more than `from` | The end of the file |

- **The file:** WAV with 48,000 samples a second, 8 to 32 bits, one or two channels, at most 300 seconds and 100 MB. To make one from another file: `ffmpeg -i voice.mp3 -ar 48000 voice.wav`.
- **The place:** without a project, `src` counts from the folder of the song. A file outside the project is refused.
- Two channels are mixed to one, as every part has one. `pan` puts it on the left or right.
- `gain`, `pan`, `mute` and `effects` work as in other parts. With `gain: 1`, it plays as loud as it was recorded.
- It starts on its beat, but does not get faster or slower with the tempo.
- An end that was cut with `from` or `to` fades for 5 milliseconds, so it does not click. The end of the song fades for 0.3 seconds.
- It has no notes, so it is not in the MIDI file. `beats.json` has its energy, so a scene can follow it with `on: energy`.
- A part with `audio` cannot have `sound`, `rhythm`, `melody`, `notes`, `blocks`, `from` or `to`.
