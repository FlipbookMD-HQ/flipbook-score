import { promises as fs } from "node:fs";
import path from "node:path";
import { LineCounter, parseDocument } from "yaml";
import { errorCode, ScoreError, type IssueCode } from "./issues.js";
import { type FieldPath, type FieldReader, quote } from "./fields.js";

const MAX_TEXT_BYTES = 1024 * 1024;

export const isInside = (root: string, target: string): boolean => {
  const relative = path.relative(root, target);
  return relative !== ".." && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative);
};

/** A path inside the project, written with forward slashes on every system. */
export const relativeTo = (root: string, target: string): string =>
  path.relative(root, target).split(path.sep).join("/");

/**
 * Finds a file named in a project file. Links are resolved before the check, so a link inside the
 * project cannot point outside it. Returns null after reporting a problem.
 */
export async function resolveInside(
  root: string,
  file: string,
  reader: FieldReader,
  at: FieldPath,
  missing: { code: IssueCode; hint: string },
): Promise<string | null> {
  const outside = () => {
    reader.add(
      at,
      `${quote(file)} is outside the project folder.`,
      "Move the file into the project and use a relative path.",
      "PATH_OUTSIDE_PROJECT",
    );
    return null;
  };
  if (path.isAbsolute(file) || path.win32.isAbsolute(file) || file.includes("\0")) return outside();
  const target = path.resolve(root, file);
  if (!isInside(root, target)) return outside();
  try {
    const real = await fs.realpath(target);
    if (!isInside(await fs.realpath(root), real)) return outside();
    if ((await fs.stat(real)).isFile()) return real;
  } catch (error) {
    if (!["ENOENT", "ENOTDIR", "ELOOP"].includes(errorCode(error) ?? "")) throw error;
  }
  reader.add(at, `${quote(file)} was not found.`, missing.hint, missing.code);
  return null;
}

export interface YamlFile {
  data: unknown;
  lineOf(path: FieldPath): number | undefined;
}

/** Reads YAML as plain data. Custom tags and oversized or deeply repeated content are rejected. */
export async function readYaml(absolute: string, file: string, code: IssueCode): Promise<YamlFile> {
  const fail = (message: string, hint: string, line?: number) =>
    new ScoreError([{ code, message, hint, file, ...(line ? { line } : {}) }]);
  const text = await readText(absolute, () =>
    fail("The file is too large.", "Keep project files under 1 MB."),
  );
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

export async function readText(
  absolute: string,
  tooLarge: () => Error,
  max = MAX_TEXT_BYTES,
): Promise<string> {
  if ((await fs.stat(absolute)).size > max) throw tooLarge();
  return fs.readFile(absolute, "utf8");
}
