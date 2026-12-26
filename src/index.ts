import pkg from "../package.json" with { type: "json" };

export const version: string = pkg.version;
export { type Note, renderScore, type TimingMap, type Track } from "./engine.js";
export { formatIssue, type Issue, type IssueCode, ScoreError } from "./issues.js";
export {
  type LoadedScore,
  loadScore,
  type Melody,
  type Mode,
  MODES,
  type Part,
  type Rhythm,
  type Score,
  type Sound,
} from "./score.js";
export { encodeWav, writeTrack } from "./write.js";
