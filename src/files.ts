import { promises as fs } from "node:fs";
import path from "node:path";
import { errorCode, ScoreError, type IssueCode } from "./issues.js";
import { type FieldPath, type FieldReader, quote } from "./fields.js";
import { MAX_TEXT_BYTES, parseYaml, type YamlFile } from "./yaml.js";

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

/** Reads a YAML file as plain data. See `parseYaml`. */
export async function readYaml(absolute: string, file: string, code: IssueCode): Promise<YamlFile> {
  const tooLarge = { code, message: "The file is too large.", hint: "Keep project files under 1 MB.", file };
  return parseYaml(await readText(absolute, () => new ScoreError([tooLarge])), file, code);
}

export async function readText(
  absolute: string,
  tooLarge: () => Error,
  max = MAX_TEXT_BYTES,
): Promise<string> {
  if ((await fs.stat(absolute)).size > max) throw tooLarge();
  return fs.readFile(absolute, "utf8");
}
