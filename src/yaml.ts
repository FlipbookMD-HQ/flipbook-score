import { LineCounter, parseDocument } from "yaml";
import type { FieldPath } from "./fields.js";
import { type IssueCode, ScoreError } from "./issues.js";

export const MAX_TEXT_BYTES = 1024 * 1024;

export interface YamlFile {
  data: unknown;
  lineOf(path: FieldPath): number | undefined;
}

/** Reads YAML as plain data. Custom tags and oversized or deeply repeated content are rejected. */
export function parseYaml(text: string, file: string, code: IssueCode): YamlFile {
  const fail = (message: string, hint: string, line?: number) =>
    new ScoreError([{ code, message, hint, file, ...(line ? { line } : {}) }]);
  if (new TextEncoder().encode(text).length > MAX_TEXT_BYTES) {
    throw fail("The file is too large.", "Keep project files under 1 MB.");
  }
  const lines = new LineCounter();
  const doc = parseDocument(text, { lineCounter: lines, prettyErrors: false });
  const problem = doc.errors[0] ?? doc.warnings[0];
  if (problem) {
    throw fail(
      `The YAML cannot be read: ${problem.message}`,
      "Check this line.",
      lines.linePos(problem.pos[0]).line,
    );
  }
  let data: unknown;
  try {
    data = doc.toJS({ maxAliasCount: 50 });
  } catch {
    throw fail("The YAML repeats too much content.", "Remove some of the YAML aliases.");
  }
  return {
    data,
    lineOf(at) {
      // A missing field has no line of its own, so use the closest part that exists.
      for (let size = at.length; size > 0; size--) {
        const node = doc.getIn(at.slice(0, size), true) as { range?: [number, number, number] } | undefined;
        if (node?.range) return lines.linePos(node.range[0]).line;
      }
      return undefined;
    },
  };
}
