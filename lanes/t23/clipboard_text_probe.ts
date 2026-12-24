// Lane t23 run 15: the ORIGINAL's createNodeClipboardTextWriter (cli/src/clipboard-text.ts) with
// everything it would run or write replaced: `runCommand` and `stdout` are always given, so no
// clipboard program starts and no clipboard is touched. (The original's own command runner is not
// exported and is not called here.)
// One JSON object per case: { name, platform, text, maxBytes, stdout, exits, answer, written, ran }.
// `stdout`: "none", "ok", "false" (write answers false) or "throws". `exits`: the exit code of each
// command in turn (null: ended by a signal; "throws": the runner fails); past its end, -1.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/clipboard_text_probe.ts
import { writeFileSync } from "node:fs";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { createNodeClipboardTextWriter } = await import(`${ROOT}/apps/zcode-cli/packages/cli/src/clipboard-text.ts`);
const LOG: string[] = [];

type Exit = number | null | "throws";
type Case = { name: string; platform: string; text: string; maxBytes?: number; stdout: "none" | "ok" | "false" | "throws"; exits: Exit[] };
const cases: Case[] = [
  { name: "linux-first", platform: "linux", text: "some text", stdout: "ok", exits: [0] },
  { name: "linux-second", platform: "linux", text: "some text", stdout: "ok", exits: [-1, 0] },
  { name: "linux-third", platform: "linux", text: "some text", stdout: "none", exits: [1, null, 0] },
  { name: "linux-only-terminal", platform: "linux", text: "some text", stdout: "ok", exits: [] },
  { name: "linux-nothing", platform: "linux", text: "some text", stdout: "none", exits: [] },
  { name: "linux-write-false", platform: "linux", text: "some text", stdout: "false", exits: [] },
  { name: "linux-write-throws", platform: "linux", text: "some text", stdout: "throws", exits: [] },
  { name: "linux-write-throws-native", platform: "linux", text: "some text", stdout: "throws", exits: [0] },
  { name: "runner-throws", platform: "linux", text: "some text", stdout: "ok", exits: ["throws", 0] },
  { name: "runner-throws-second", platform: "linux", text: "some text", stdout: "none", exits: [1, "throws"] },
  { name: "darwin", platform: "darwin", text: "some text", stdout: "none", exits: [0] },
  { name: "darwin-fails", platform: "darwin", text: "some text", stdout: "none", exits: [1, 0] },
  { name: "win32", platform: "win32", text: "some text", stdout: "none", exits: [0] },
  { name: "other-none", platform: "freebsd", text: "some text", stdout: "none", exits: [0] },
  { name: "other-terminal", platform: "freebsd", text: "some text", stdout: "ok", exits: [0] },
  { name: "empty", platform: "linux", text: "", stdout: "ok", exits: [0] },
  { name: "empty-no-target", platform: "freebsd", text: "", stdout: "none", exits: [] },
  { name: "empty-max-zero", platform: "linux", text: "", maxBytes: 0, stdout: "ok", exits: [0] },
  { name: "lines", platform: "linux", text: " a\r\n\tb\u0007\u001b[0m\n", stdout: "ok", exits: [0] },
  { name: "wide", platform: "linux", text: "\u00e9 \u4e2d \ud834\udd1e", stdout: "ok", exits: [0] },
  { name: "at-limit", platform: "linux", text: "\u00e9\u00e9", maxBytes: 4, stdout: "ok", exits: [0] },
  { name: "over-limit", platform: "linux", text: "\u00e9\u00e9", maxBytes: 3, stdout: "ok", exits: [0] },
  { name: "limit-zero", platform: "linux", text: "a", maxBytes: 0, stdout: "ok", exits: [0] },
];
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));
const add = (row: unknown) =>
  LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const call = async (given: Case) => {
  const written: string[] = [];
  const ran: unknown[] = [];
  const stdout = given.stdout === "none" ? {} : { stdout: { write: (chunk: string) => {
    if (given.stdout === "throws") throw new Error("the output is closed");
    written.push(chunk);
    return given.stdout === "ok";
  } } };
  const write = createNodeClipboardTextWriter({
    platform: given.platform, ...stdout, ...(given.maxBytes === undefined ? {} : { maxBytes: given.maxBytes }),
    runCommand: async (file: string, args: string[], options: { input: string }) => {
      const exit = given.exits[ran.length] ?? (ran.length < given.exits.length ? null : -1);
      ran.push([file, args, options.input]);
      if (exit === "throws") throw new Error("the runner failed");
      return { exitCode: exit };
    },
  });
  let answer: unknown;
  try {
    await write(given.text);
    answer = "ok";
  } catch (error) {
    answer = { error: message(error) };
  }
  return { answer, written, ran };
};
for (const given of cases) add({ ...given, ...(await call(given)) });
// The limit without `maxBytes`: a text of one letter, `repeat` times; its output is not recorded.
for (const repeat of [1024 * 1024, 1024 * 1024 + 1]) {
  const { answer, written, ran } = await call({ name: "", platform: "linux", text: "a".repeat(repeat), stdout: "ok", exits: [0] });
  add({ name: "default-limit", repeat, answer, writtenLength: written.join("").length, runs: ran.length });
}
writeFileSync(`${REPO}/lanes/t23/clipboard_text_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} cases`);
process.exit(0);
