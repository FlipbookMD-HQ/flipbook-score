import { randomUUID } from "node:crypto";
import { promises as fs } from "node:fs";
import path from "node:path";
import type { Track } from "./engine.js";
import { quote } from "./fields.js";
import { errorCode, ScoreError } from "./issues.js";

/** Stereo, 24-bit. */
export function encodeWav({ sampleRate, left, right }: Pick<Track, "sampleRate" | "left" | "right">): Buffer {
  const FRAME = 6;
  const wav = Buffer.alloc(44 + left.length * FRAME);
  wav.write("RIFF", 0);
  wav.writeUInt32LE(wav.length - 8, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(2, 22);
  wav.writeUInt32LE(sampleRate, 24);
  wav.writeUInt32LE(sampleRate * FRAME, 28);
  wav.writeUInt16LE(FRAME, 32);
  wav.writeUInt16LE(24, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(left.length * FRAME, 40);
  const sample = (value: number) => Math.round(Math.max(-1, Math.min(1, value)) * 0x7fffff);
  for (let i = 0; i < left.length; i++) {
    wav.writeIntLE(sample(left[i]!), 44 + i * FRAME, 3);
    wav.writeIntLE(sample(right[i]!), 47 + i * FRAME, 3);
  }
  return wav;
}

/** The final `track.wav` arrives with its timing map in US-54, so Motion never sees one without the other. */
export const PREVIEW_FILE = "preview.wav";

/** Writes the audio. A failed write leaves an earlier file as it was. Returns the new file's path. */
export async function writePreview(track: Track, dir: string): Promise<string> {
  const target = path.join(path.resolve(dir), PREVIEW_FILE);
  const temporary = `${target}.${randomUUID()}.tmp`;
  try {
    await fs.mkdir(path.dirname(target), { recursive: true });
    await fs.writeFile(temporary, encodeWav(track));
    await fs.rename(temporary, target);
    return target;
  } catch (error) {
    await fs.rm(temporary, { force: true }).catch(() => {});
    throw new ScoreError([
      {
        code: "WRITE_FAILED",
        message: `${quote(dir)} could not be written (${errorCode(error) ?? "unknown error"}).`,
        hint: "Check the folder's permissions and free disk space.",
      },
    ]);
  }
}
