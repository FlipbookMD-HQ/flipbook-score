import type { Issue, IssueCode } from "./issues.js";

export type FieldPath = readonly (string | number)[];
export type Fields = Record<string, unknown>;

/** Quotes a value from a file. JSON escapes keep control characters out of the terminal. */
export const quote = (value: unknown): string => JSON.stringify(value) ?? String(value);
export const list = (values: readonly string[]): string => values.join(", ");

export function formatPath(path: FieldPath): string {
  return path.reduce<string>(
    (text, part) => (typeof part === "number" ? `${text}[${part}]` : text ? `${text}.${part}` : part),
    "",
  );
}

function distance(a: string, b: string): number {
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      next[j] = Math.min(next[j - 1]! + 1, row[j]! + 1, row[j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    row = next;
  }
  return row[b.length]!;
}

/** "Did you mean …?" for a likely typo, otherwise the accepted values. */
export function suggest(value: unknown, accepted: readonly string[]): string {
  if (accepted.length === 0) return "None are available.";
  if (typeof value === "string" && value.length <= 80) {
    const close = accepted.find(
      (name) => distance(value.toLowerCase(), name.toLowerCase()) <= Math.min(2, name.length / 2),
    );
    if (close) return `Did you mean ${quote(close)}?`;
  }
  return `Use one of: ${list(accepted)}.`;
}

interface NumberRule {
  min?: number;
  max?: number;
  /** The value must be greater than this. */
  above?: number;
  integer?: boolean;
}

function describeNumber({ min, max, above, integer }: NumberRule): string {
  const parts = [
    above !== undefined && `more than ${above}`,
    min !== undefined && `at least ${min}`,
    max !== undefined && `at most ${max}`,
  ].filter(Boolean);
  return `Use a ${integer ? "whole " : ""}number${parts.length ? ` that is ${parts.join(" and ")}` : ""}.`;
}

/** Reads fields from untrusted data and collects every mistake instead of stopping at the first. */
export class FieldReader {
  readonly issues: Issue[] = [];

  constructor(
    private readonly code: IssueCode,
    private readonly file: string,
    private readonly lineOf: (path: FieldPath) => number | undefined = () => undefined,
  ) {}

  add(path: FieldPath, message: string, hint: string, code: IssueCode = this.code): void {
    const line = this.lineOf(path);
    this.issues.push({
      code,
      message,
      hint,
      file: this.file,
      ...(path.length ? { path: formatPath(path) } : {}),
      ...(line ? { line } : {}),
    });
  }

  object(value: unknown, path: FieldPath, allowed: readonly string[]): Fields | null {
    if (value === null || typeof value !== "object" || Array.isArray(value)) {
      this.add(path, "Expected a group of fields.", `Add one or more of: ${list(allowed)}.`);
      return null;
    }
    for (const key of Object.keys(value)) {
      if (!allowed.includes(key)) {
        this.add([...path, key], `Unknown field ${quote(key)}.`, suggest(key, allowed));
      }
    }
    return value as Fields;
  }

  array(from: Fields, key: string, path: FieldPath): unknown[] {
    const value = from[key];
    if (value === undefined) return [];
    if (Array.isArray(value)) return value;
    this.add([...path, key], `${quote(key)} must be a list.`, "Start each item with a dash.");
    return [];
  }

  /** True when the field is present. Reports a missing required field. */
  private present(from: Fields, key: string, path: FieldPath, required: boolean, hint: string): boolean {
    if (from[key] !== undefined && from[key] !== null) return true;
    if (required) this.add([...path, key], `Missing field ${quote(key)}.`, hint);
    return false;
  }

  number(from: Fields, key: string, path: FieldPath, rule: NumberRule = {}, required = false) {
    const hint = describeNumber(rule);
    if (!this.present(from, key, path, required, hint)) return undefined;
    const value = from[key];
    if (this.isNumber(value, rule)) return value;
    this.add([...path, key], `${quote(value)} is not valid for ${quote(key)}.`, hint);
    return undefined;
  }

  private isNumber(value: unknown, rule: NumberRule): value is number {
    return (
      typeof value === "number" &&
      Number.isFinite(value) &&
      (!rule.integer || Number.isInteger(value)) &&
      (rule.min === undefined || value >= rule.min) &&
      (rule.max === undefined || value <= rule.max) &&
      (rule.above === undefined || value > rule.above)
    );
  }

  string(from: Fields, key: string, path: FieldPath, max: number, required = false): string | undefined {
    const hint = `Use text with 1 to ${max} characters.`;
    if (!this.present(from, key, path, required, hint)) return undefined;
    const value = from[key];
    if (typeof value === "string" && value.trim() && [...value].length <= max) return value;
    this.add([...path, key], `${quote(key)} is not valid text.`, hint);
    return undefined;
  }

  boolean(from: Fields, key: string, path: FieldPath): boolean | undefined {
    const hint = "Use true or false.";
    const value = from[key];
    if (!this.present(from, key, path, false, hint) || typeof value === "boolean") {
      return value as boolean | undefined;
    }
    this.add([...path, key], `${quote(value)} is not valid for ${quote(key)}.`, hint);
    return undefined;
  }

  choice<T extends string>(
    from: Fields,
    key: string,
    path: FieldPath,
    accepted: readonly T[],
    required = false,
  ) {
    if (!this.present(from, key, path, required, `Use one of: ${list(accepted)}.`)) return undefined;
    const value = from[key];
    const match = accepted.find((item) => item === value);
    if (match === undefined) {
      this.add([...path, key], `${quote(value)} is not valid for ${quote(key)}.`, suggest(value, accepted));
    }
    return match;
  }

  /** False when the rest of the file should not be read, because its format is unknown. */
  version(from: Fields): boolean {
    const value = from.version;
    if (value === 1) return true;
    if (typeof value === "number" && value > 1) {
      this.add(
        ["version"],
        `This file uses version ${value}, but this tool reads version 1.`,
        "Update with: npm install -g @flipbook-md/score@latest.",
        "VERSION_UNSUPPORTED",
      );
      return false;
    }
    this.add(["version"], "The file version is missing or not valid.", "Add: version: 1");
    return true;
  }
}
