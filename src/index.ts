import pkg from "../package.json" with { type: "json" };

export const version: string = pkg.version;
export { type Audio, EngineError, type EngineInput, type Note, renderNotes } from "./engine.js";
