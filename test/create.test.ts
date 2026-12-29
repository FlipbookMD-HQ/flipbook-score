import { promises as fs } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { createSong, loadScore } from "../src/index.js";
import { folder, run } from "./helpers.js";

describe("flipbook score new", () => {
  it("creates a song that exports without warnings", async () => {
    const dir = path.join(await folder(), "Minha canção: 1");
    const made = await run("new", dir);
    expect(made).toMatchObject({ code: 0, err: "" });
    expect((await fs.readdir(dir)).sort()).toEqual(["project.yml", "track.score.yml"]);
    expect(await fs.readFile(path.join(dir, "project.yml"), "utf8")).toContain('title: "Minha canção: 1"');
    expect(await run("export", dir)).toMatchObject({ code: 0, err: "" });
  });

  it("uses an empty folder and the given title, and prints JSON", async () => {
    const dir = await folder();
    const { code, out } = await run("new", dir, "--title", "My song", "--json");
    expect(code).toBe(0);
    expect(JSON.parse(out)).toEqual({
      ok: true,
      files: [path.join(dir, "project.yml"), path.join(dir, "track.score.yml")],
      warnings: [],
      errors: [],
    });
    expect(await fs.readFile(path.join(dir, "project.yml"), "utf8")).toBe(
      "version: 1\ntitle: My song\nscore: track.score.yml\n",
    );
    expect((await loadScore(dir)).score.parts).toHaveLength(3);
  });

  it.each([".hidden", "notes.txt"])("does not change a folder with %s", async (name) => {
    const dir = await folder({ [name]: "mine" });
    const { code, err } = await run("new", dir);
    expect(code).toBe(1);
    expect(err).toContain("PROJECT_EXISTS");
    expect(await fs.readdir(dir)).toEqual([name]);
  });

  it("does not replace a file, and removes what it could not finish", async () => {
    const dir = await folder({ song: "mine" });
    await expect(createSong(path.join(dir, "song"))).rejects.toThrow(/PROJECT_EXISTS/);
    await expect(createSong(path.join(dir, "new"), { title: " " })).rejects.toThrow(/PROJECT_INVALID/);
    expect(await fs.readdir(dir)).toEqual(["song"]);
  });

  it("asks for a folder", async () => {
    expect(await run("new")).toMatchObject({ code: 1, err: expect.stringContaining("Give a folder") });
    expect(await run("toString")).toMatchObject({ code: 1, err: expect.stringContaining("Unknown command") });
  });
});
