import { readFile } from "node:fs/promises";
import { setImmediate } from "node:timers/promises";
import { type Note, startTrack } from "./call.js";
import type { Issue } from "./issues.js";
import type { Score } from "./parse.js";

/** `beats.json`. Times are seconds from the first audio sample. See schema/beats.schema.json. */
export interface TimingMap {
  version: 1;
  duration: number;
  /** The audio these times belong to. */
  audio: { file: string; sampleRate: number; sha256: string };
  /** `index` counts from the start of the track, and `beat` from the start of its bar. */
  beats: { index: number; time: number; bar: number; beat: number }[];
  /** Sorted by time. */
  notes: Note[];
  /** Values from 0 to 1, `rate` times a second. The mix and each part reach 1 at their loudest moment. */
  energy: { rate: number; mix: number[]; parts: Record<string, number[]> };
}

export interface Track {
  sampleRate: number;
  left: Float32Array;
  right: Float32Array;
  /** The timing map, before it is linked to an audio file. */
  timing: Omit<TimingMap, "audio">;
  /** A Standard MIDI File. */
  midi: Uint8Array;
  warnings: Issue[];
}

const SAMPLE_RATE = 48_000;
let compiled: Promise<WebAssembly.Module> | undefined;

export function loadEngine(): Promise<WebAssembly.Module> {
  // Both dist/ and src/ sit beside wasm/.
  compiled ??= readFile(new URL("../wasm/engine.wasm", import.meta.url)).then((bytes) =>
    WebAssembly.compile(bytes),
  );
  return compiled;
}

interface Answer {
  notes: Note[];
  /** How much a mix that was too loud was turned down, or 1. */
  gain: number;
  /** Parts with notes that still sounded at the end. */
  trimmed: string[];
  /** Parts whose effects still sounded at the end. */
  ringing: string[];
  /** The beat where the track ends. */
  beats: number;
  beatTimes: number[];
  energy: TimingMap["energy"];
}

/** A millionth of a second is far shorter than one sample. */
const round = (seconds: number) => Math.round(seconds * 1e6) / 1e6;

export interface RenderOptions {
  /** Stops between two parts. */
  signal?: AbortSignal;
  /** Counts parts. */
  onProgress?(progress: { done: number; total: number }): void;
}

/** Turns a score into stereo audio, a timing map and MIDI. Reads and writes no project files. */
export async function renderScore(score: Score, { signal, onProgress }: RenderOptions = {}): Promise<Track> {
  signal?.throwIfAborted();
  const track = startTrack(await loadEngine(), score);
  for (let done = 1; track.step(); done++) {
    onProgress?.({ done, total: score.parts.length });
    // Lets a cancel in, and anything else that waits.
    await setImmediate();
    signal?.throwIfAborted();
  }
  const { answer, left, right, midi } = track.finish();
  const { notes, gain, trimmed, ringing, beats, beatTimes, energy } = answer as Answer;
  const warnings: Issue[] = [];
  if (gain < 1) {
    const message = `The mix was ${(-20 * Math.log10(gain)).toFixed(1)} dB too loud and was turned down.`;
    const hint = "It is not distorted. For more control, lower the gain of some parts.";
    warnings.push({ code: "LEVEL_REDUCED", message, hint });
  }
  const muted = score.parts.filter((part) => part.mute).map((part) => JSON.stringify(part.id));
  if (muted.length) {
    const message = `Muted, so missing from the track: ${muted.join(", ")}.`;
    warnings.push({ code: "PART_MUTED", message, hint: 'To hear them, remove "mute" from these parts.' });
  }
  const end = beats.toFixed(1).replace(/\.0$/, "");
  for (const { id, from, to = 0, mute, notes } of score.parts) {
    if (notes) {
      const lost = notes.filter(({ beat }) => beat >= beats - 1e-9).length;
      if (mute || !lost) continue;
      const which = lost === 1 ? "1 note" : `${lost} notes`;
      warnings.push({
        code: "NOTES_TRIMMED",
        message: `${which} of the part ${JSON.stringify(id)} ${lost === 1 ? "starts" : "start"} after the end of the track, at beat ${end}.`,
        hint: "Make the duration longer, or remove them.",
      });
      continue;
    }
    if (mute || Math.max(from, to) <= beats + 1e-6) continue;
    const message = `The part ${JSON.stringify(id)} runs past the end of the track, at beat ${end}.`;
    warnings.push({
      code: "NOTES_TRIMMED",
      message,
      hint: "Make the duration longer, or use smaller beats.",
    });
  }
  if (trimmed.length) {
    const names = trimmed.map((id) => JSON.stringify(id)).join(", ");
    const message = `Notes still sounded when the track ended and were faded out, in: ${names}.`;
    const hint = `To let them ring, stop these parts before beat ${end} with "to", or make the duration longer.`;
    warnings.push({ code: "NOTES_TRIMMED", message, hint });
  }
  if (ringing.length) {
    const names = ringing.map((id) => JSON.stringify(id)).join(", ");
    const message = `An echo or reverb still sounded when the track ended and was faded out, in: ${names}.`;
    const hint = `To let it ring, stop these parts earlier than beat ${end}, or make the duration longer.`;
    warnings.push({ code: "EFFECT_TRIMMED", message, hint });
  }
  const timing: Track["timing"] = {
    version: 1,
    duration: left.length / SAMPLE_RATE,
    beats: beatTimes.map((time, index) => ({
      index,
      time: round(time),
      bar: Math.floor(index / score.beatsPerBar),
      beat: index % score.beatsPerBar,
    })),
    notes: notes.map((note) => ({
      ...note,
      time: round(note.time),
      duration: round(note.duration),
      velocity: round(note.velocity),
    })),
    energy,
  };
  return { sampleRate: SAMPLE_RATE, left, right, timing, midi, warnings };
}
