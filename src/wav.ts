import type { Issue } from "./issues.js";

/** Reads WAV files for recordings in a score. Works in a browser too. */

/** The engine's own rate. Another one would change the speed and pitch. */
const RATE = 48_000;
export const MAX_AUDIO_SECONDS = 300;
export const MAX_AUDIO_BYTES = 100_000_000;

/** `damaged` means that another format would not help: the file itself has a problem. */
type Problem = Pick<Issue, "message" | "hint"> & { damaged?: boolean };
export type Recording =
  { samples: Float32Array<ArrayBuffer>; problem: null } | { samples: null; problem: Problem };

const SAVE = "Save it as WAV with 48,000 samples a second, 16 or 24 bits, and one or two channels.";
const DAMAGED = "Export or copy the file again.";

export const TOO_LARGE: Problem = {
  message: "The recording is larger than 100 MB.",
  hint: "Use a shorter one, or save it with 16 bits.",
};

const PCM = 1;
const FLOAT = 3;
/** The real format follows later in the header. */
const EXTENSIBLE = 0xfffe;

type Read = (view: DataView, at: number) => number;
const FORMATS: Record<string, Read> = {
  [`${PCM}/8`]: (view, at) => (view.getUint8(at) - 128) / 128,
  [`${PCM}/16`]: (view, at) => view.getInt16(at, true) / 32_768,
  [`${PCM}/24`]: (view, at) => (view.getUint16(at, true) | (view.getInt8(at + 2) << 16)) / 8_388_608,
  [`${PCM}/32`]: (view, at) => view.getInt32(at, true) / 2_147_483_648,
  [`${FLOAT}/32`]: (view, at) => view.getFloat32(at, true),
  [`${FLOAT}/64`]: (view, at) => view.getFloat64(at, true),
};

/** Where the sound is in a WAV file, so that a piece of a large one can be read alone. */
export interface WavLayout {
  /** Samples for each channel. */
  frames: number;
  /** The byte of the first sample, and the bytes from one sample to the next. */
  start: number;
  frameSize: number;
  /** Turns whole frames of the file into samples, mixed to one channel. */
  decode(bytes: Uint8Array): Float32Array<ArrayBuffer>;
}
export type WavInspection = { layout: WavLayout; problem: null } | { layout: null; problem: Problem };

const refuse = (message: string, hint = SAVE) => ({
  layout: null,
  problem: { message, hint, ...(hint === DAMAGED ? { damaged: true } : {}) },
});
const viewOf = (bytes: ArrayBuffer | Uint8Array) =>
  ArrayBuffer.isView(bytes)
    ? new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    : new DataView(bytes);

/**
 * Reads the header of a WAV file with `size` bytes. `bytes` can be only its start: the result is null
 * when the sound begins later.
 */
export function inspectWav(bytes: ArrayBuffer | Uint8Array, size = bytes.byteLength): WavInspection | null {
  if (size > MAX_AUDIO_BYTES) return { layout: null, problem: TOO_LARGE };
  const view = viewOf(bytes);
  const has = (end: number) => end <= view.byteLength;
  const name = (at: number) => String.fromCharCode(...[0, 1, 2, 3].map((i) => view.getUint8(at + i)));
  if (size < 12) return refuse("This is not a WAV file.");
  if (!has(12)) return null;
  if (name(0) !== "RIFF" || name(8) !== "WAVE") return refuse("This is not a WAV file.");

  let format: Format | null = null;
  // Chunks: a name, a size, and data that is filled up to an even length.
  for (let at = 12; at + 8 <= size;) {
    if (!has(at + 8)) return null;
    const [chunk, length, start] = [name(at), view.getUint32(at + 4, true), at + 8];
    if (start + length > size) {
      return refuse(
        chunk === "data" ? "The end of the recording is missing." : "The file is damaged.",
        DAMAGED,
      );
    }
    if (chunk === "fmt ") {
      if (length < 16) return refuse("The file is damaged.", DAMAGED);
      if (!has(start + length)) return null;
      const kind = view.getUint16(start, true);
      format = {
        kind: kind === EXTENSIBLE && length >= 26 ? view.getUint16(start + 24, true) : kind,
        channels: view.getUint16(start + 2, true),
        rate: view.getUint32(start + 4, true),
        frameSize: view.getUint16(start + 12, true),
        bits: view.getUint16(start + 14, true),
      };
    }
    if (chunk === "data")
      return format ? layoutOf(start, length, format) : refuse("The file is damaged.", DAMAGED);
    at = start + length + (length % 2);
  }
  return refuse("The file has no sound in it.", DAMAGED);
}

interface Format {
  kind: number;
  channels: number;
  rate: number;
  frameSize: number;
  bits: number;
}

function layoutOf(start: number, length: number, format: Format): WavInspection {
  const { kind, channels, rate, frameSize, bits } = format;
  const read = FORMATS[`${kind}/${bits}`];
  if (!read) return refuse("This kind of WAV file cannot be read.");
  if (rate !== RATE)
    return refuse(`The recording has ${rate.toLocaleString("en")} samples a second instead of 48,000.`);
  if (channels !== 1 && channels !== 2) return refuse(`The recording has ${channels} channels.`);
  if (frameSize !== (channels * bits) / 8) return refuse("The file is damaged.", DAMAGED);
  const frames = Math.floor(length / frameSize);
  if (!frames) return refuse("The file has no sound in it.", DAMAGED);
  if (frames > MAX_AUDIO_SECONDS * RATE)
    return refuse("The recording is longer than 300 seconds.", "Cut it into shorter files.");
  const decode = (bytes: Uint8Array) => {
    const view = viewOf(bytes);
    const samples = new Float32Array(Math.floor(bytes.byteLength / frameSize));
    for (let i = 0; i < samples.length; i++) {
      const at = i * frameSize;
      samples[i] = channels === 1 ? read(view, at) : (read(view, at) + read(view, at + frameSize / 2)) / 2;
    }
    return samples;
  };
  return { layout: { frames, start, frameSize, decode }, problem: null };
}

/** The samples of a WAV file, mixed to one channel, or why it cannot be used. */
export function readWav(bytes: ArrayBuffer | Uint8Array): Recording {
  // The whole file is here, so nothing can be missing.
  const { layout, problem } = inspectWav(bytes)!;
  if (!layout) return { samples: null, problem };
  const { start, frames, frameSize, decode } = layout;
  const all = ArrayBuffer.isView(bytes) ? bytes : new Uint8Array(bytes);
  const samples = decode(all.subarray(start, start + frames * frameSize));
  // Infinity and NaN stay in the sum.
  const isFine = Number.isFinite(samples.reduce((sum, value) => sum + value, 0));
  return isFine
    ? { samples, problem: null }
    : { samples: null, problem: refuse("The file is damaged.", DAMAGED).problem };
}
