import { createHash } from "node:crypto";
import { promises as fs } from "node:fs";
import path from "node:path";
import type { TimingMap, Track } from "./engine.js";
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

const NAMES = ["track.wav", "track.mid", "beats.json"] as const;

/** Fails when a folder, or anything else that is not a file, already has one of the names. */
async function exists(file: string): Promise<boolean> {
  const found = await fs.lstat(file).catch((error: unknown) => {
    if (errorCode(error) === "ENOENT") return null;
    throw error;
  });
  if (found?.isDirectory()) throw Object.assign(new Error("Not a file"), { code: "EISDIR" });
  return found !== null;
}

/** Puts every staged file in place, or puts the old ones back. */
async function replaceAll(staged: string, dir: string): Promise<void> {
  const undo: (() => Promise<void>)[] = [];
  try {
    for (const name of NAMES) {
      const [target, old] = [path.join(dir, name), path.join(staged, `old-${name}`)];
      if (await exists(target)) {
        await fs.rename(target, old);
        undo.unshift(() => fs.rename(old, target));
      }
      await fs.rename(path.join(staged, name), target);
      undo.unshift(() => fs.rm(target));
    }
  } catch (error) {
    for (const step of undo) await step();
    throw error;
  }
}

/**
 * Writes `track.wav`, `track.mid` and `beats.json` as one set. If it fails or is cancelled, the set
 * that was there before stays. Returns the paths of the new files.
 */
export async function writeTrack(
  track: Track,
  dir: string,
  { signal }: { signal?: AbortSignal } = {},
): Promise<{ files: string[] }> {
  signal?.throwIfAborted();
  const root = path.resolve(dir);
  const wav = encodeWav(track);
  const { version, duration, ...rest } = track.timing;
  const audio = {
    file: NAMES[0],
    sampleRate: track.sampleRate,
    sha256: createHash("sha256").update(wav).digest("hex"),
  };
  const timing: TimingMap = { version, duration, audio, ...rest };
  const data = [wav, track.midi, `${JSON.stringify(timing)}\n`];
  let staged: string | undefined;
  try {
    await fs.mkdir(root, { recursive: true });
    staged = await fs.mkdtemp(path.join(root, ".track-"));
    for (const [i, name] of NAMES.entries()) {
      await fs.writeFile(path.join(staged, name), data[i]!, { signal });
    }
    signal?.throwIfAborted();
    await replaceAll(staged, root);
  } catch (error) {
    if (signal?.aborted) throw signal.reason;
    throw new ScoreError([
      {
        code: "WRITE_FAILED",
        message: `${quote(dir)} could not be written (${errorCode(error) ?? "unknown error"}).`,
        hint: "Check the folder's permissions and free disk space.",
      },
    ]);
  } finally {
    // Keeps an old file that could not be put back, instead of deleting the only copy.
    const left = staged ? await fs.readdir(staged).catch(() => []) : [];
    const lost = await Promise.all(
      left
        .filter((name) => name.startsWith("old-"))
        .map((name) =>
          fs.access(path.join(root, name.slice(4))).then(
            () => false,
            () => true,
          ),
        ),
    );
    if (staged && !lost.includes(true)) await fs.rm(staged, { recursive: true, force: true }).catch(() => {});
  }
  return { files: NAMES.map((name) => path.join(root, name)) };
}
