// Makes the published example of a timing map. Run: npm run example
import { rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { loadScore, renderScore, writeTrack } from "../dist/index.js";

const dir = fileURLToPath(new URL("../schema/example", import.meta.url));
const { score } = await loadScore(`${dir}/example.score.yml`);
await writeTrack(await renderScore(score), dir);
// Readers of a timing map do not need the MIDI file.
rmSync(`${dir}/track.mid`);
