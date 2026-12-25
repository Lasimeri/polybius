// Rows of packages/services/src/session/sessionTitle.ts and legacyTaskSessionFile.ts.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/session_files_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/session_files_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { deriveSessionTitle } = await import(`${PACKAGES}/services/src/session/sessionTitle.ts`);
const legacy = await import(`${PACKAGES}/services/src/session/legacyTaskSessionFile.ts`);

const KINDS = ["image", "audio", "video", "pdf", "file"];
const attach = (count: number, first = 0) => Array.from({ length: count }, (_, index) => {
  const kind = KINDS[(first + index) % KINDS.length];
  return { kind, filename: `${kind}-${index}.bin`, mimeType: "a/b", dataBase64: "", textContent: "" };
});
// Characters outside the first plane: U+1D49C, a letter of mathematics.
const PAIR = "\u{1d49c}";
const TITLES: [string, unknown[]][] = [
  ["", []], ["hello", []], [" ", []], ["  padded  ", []], ["a\nb", []], ["\n", attach(1)],
  ["x".repeat(49), []], ["x".repeat(50), []], ["x".repeat(51), []], ["x".repeat(500), []],
  [`${"x".repeat(48)}${PAIR}`, []], [`${"x".repeat(49)}${PAIR}`, []],
  [`${"x".repeat(48)}${PAIR}y`, []], [PAIR.repeat(25), []], [PAIR.repeat(26), []],
  ["\u00e9".repeat(51), []], [`${"x".repeat(49)} y`, []], [`${" ".repeat(60)}z`, []],
  ["text", attach(2)], ["", attach(1)], ["", attach(2)], ["", attach(3)], [" ", attach(2)],
  ["", attach(1, 1)], ["", attach(1, 2)], ["", attach(1, 3)], ["", attach(1, 4)],
  ["", attach(6, 1)],
  ["", [{ ...attach(1)[0], filename: "" }]], ["", [{ ...attach(1)[0], filename: "" }, ...attach(1)]],
  ["", [{ ...attach(1)[0], filename: "n".repeat(60) }]],
  ["", [{ ...attach(1)[0], filename: "n".repeat(60) }, ...attach(1)]],
];

const META = {
  taskId: "t", traceId: "r", title: "T", workspacePath: "/w", createdAt: 1, updatedAt: 2,
};
const without = (key: string) => Object.fromEntries(Object.entries(META).filter(([k]) => k !== key));
const FILES: unknown[] = [
  { meta: META, messages: [] },
  { meta: { ...META, mode: "plan" }, messages: [] },
  { meta: { ...META, mode: "build" }, messages: [] },
  { meta: { ...META, mode: "yolo" }, messages: [] },
  { meta: { ...META, mode: "no-such-mode" }, messages: [] },
  { meta: { ...META, mode: null }, messages: [] },
  { meta: { ...META, mode: 5 }, messages: [] },
  { meta: { ...META, unknown: 1 }, messages: [], other: 2 },
  { meta: { ...META, provider: "claude" }, messages: [] },
  { meta: { ...META, model: "m", thoughtLevel: "high" }, messages: [], fileChanges: [], turnCheckpoints: [] },
  { messages: [], meta: { updatedAt: 2, ...META } },
  { meta: without("taskId"), messages: [] },
  { meta: { ...META, taskId: "" }, messages: [] },
  { meta: { ...META, createdAt: -1 }, messages: [] },
  { meta: { ...META, createdAt: 1.5 }, messages: [] },
  { meta: META }, { messages: [] }, { meta: META, messages: null },
  { meta: META, messages: [5] }, {}, null, [], "text", 5,
];

const small = process.argv[2] === "small";
const pick = <T>(list: T[]) => (small ? list.slice(0, 2) : list);
// A title cut through a surrogate pair ends in a lone unit, which no strict reader of JSON takes:
// the row holds the well formed text (U+FFFD in its place) and says so in `lone`.
const titles = pick(TITLES).map(([content, attachments]) => {
  const title = deriveSessionTitle(content, attachments);
  return { kind: "title", content, attachments, title: title.toWellFormed(), lone: !title.isWellFormed() };
});
const files = pick(FILES).map((input) => {
  const safe = legacy.safeParseLegacyTaskSessionFile(input);
  let value: unknown = null;
  let thrown: string | null = null;
  try {
    value = legacy.parseLegacyTaskSessionFile(input);
  } catch (error) {
    thrown = (error as Error).message;
  }
  return {
    kind: "file", input, success: safe.success,
    text: safe.success ? JSON.stringify(safe.data) : null,
    same: safe.success ? JSON.stringify(value) === JSON.stringify(safe.data) : thrown === safe.error.message,
    issues: safe.success ? null : safe.error.issues.map(
      (issue: { path: PropertyKey[]; message: string }) => ({ path: issue.path, message: issue.message }),
    ),
  };
});
const rows = [...titles, ...files];
const text = `${[{ kind: "meta", rows: rows.length }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`
  .replace(/[^\n\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (small) {
  for (const row of titles) console.log(row.title);
  for (const row of files) console.log(row.success, row.same, row.text);
} else if (process.argv[2] === "record" || process.argv[2] === "uncommitted-again") {
  // `uncommitted-again` was used once: the first record held a lone surrogate and was no JSON.
  const out = new URL("./session_files_probe.out", import.meta.url).pathname;
  if (process.argv[2] === "record" && existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`titles ${titles.length}, files ${files.length}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}
