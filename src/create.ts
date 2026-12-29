import { promises as fs } from "node:fs";
import path from "node:path";
import { stringify } from "yaml";
import { quote } from "./fields.js";
import { errorCode, type IssueCode, ScoreError } from "./issues.js";
import { PROJECT_FILE } from "./score.js";

const SONG = "track.score.yml";
// Both dist/ and src/ sit beside starter/.
const STARTER = new URL(`../starter/${SONG}`, import.meta.url);

/** Creates a song that already plays. The folder must be new or empty; nothing is overwritten. */
export async function createSong(
  dir: string,
  { title }: { title?: string } = {},
): Promise<{ files: string[] }> {
  const root = path.resolve(dir);
  const fail = (code: IssueCode, message: string, hint: string) => new ScoreError([{ code, message, hint }]);
  const name = title?.trim() ?? ([...path.basename(root)].slice(0, 80).join("").trim() || "My song");
  if (!name || [...name].length > 80) {
    throw fail("PROJECT_INVALID", "The title is not valid.", "Use text with 1 to 80 characters.");
  }
  const taken = () =>
    fail(
      "PROJECT_EXISTS",
      `${quote(dir)} already has files. Nothing was changed.`,
      "Choose a new or empty folder.",
    );

  let firstCreated: string | undefined;
  const written: string[] = [];
  try {
    firstCreated = await fs.mkdir(root, { recursive: true });
    if ((await fs.readdir(root)).length) throw taken();
    const save = async (file: string, data: string) => {
      await fs.writeFile(path.join(root, file), data, { flag: "wx" });
      written.push(path.join(root, file));
    };
    await save(SONG, await fs.readFile(STARTER, "utf8"));
    await save(PROJECT_FILE, stringify({ version: 1, title: name, score: SONG }));
  } catch (error) {
    // Undo only what this call made, so the user can simply try again.
    await Promise.all(written.map((file) => fs.rm(file, { force: true })));
    if (firstCreated) await fs.rmdir(root).catch(() => {});
    if (error instanceof ScoreError) throw error;
    if (["EEXIST", "ENOTDIR"].includes(errorCode(error) ?? "")) throw taken();
    throw fail(
      "WRITE_FAILED",
      `${quote(dir)} could not be written (${errorCode(error) ?? "unknown error"}).`,
      "Check the folder's permissions and free disk space.",
    );
  }
  return { files: [PROJECT_FILE, SONG] };
}
