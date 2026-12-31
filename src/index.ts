import pkg from "../package.json" with { type: "json" };

export const version: string = pkg.version;
export type { Note } from "./call.js";
export { createSong } from "./create.js";
export { renderScore, type RenderOptions, type TimingMap, type Track } from "./engine.js";
export { formatIssue, type Issue, type IssueCode, ScoreError } from "./issues.js";
export {
  type Block,
  type Melody,
  type Mode,
  MODES,
  type Part,
  type Rhythm,
  type Score,
  type Sound,
} from "./parse.js";
export { findScore, type LoadedScore, loadScore } from "./score.js";
export { audioIn, type AudioReader } from "./recordings.js";
export { encodeWav, writeTrack } from "./write.js";
