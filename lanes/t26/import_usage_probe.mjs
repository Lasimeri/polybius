// Rows of the original for session/claude-native/buildImportedClaudeTaskFile.ts,
// session/claude-native/sessionHistoryJsonl.ts and storage/domain/usageAggregate.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/import_usage_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/import_usage_probe.mjs record
//
// The kinds: `id` (two texts and the id), `build` (a source, the filter paths or null for the
// default, the override or null; the file or the error, the random trace id written as TRACE when it
// has the form of a UUID), `lines` (the bytes of a file as `hex`, or a `place` without one; a reader
// with its limit; the records or the error, the scratch directory written as SCRATCH) and `usage`
// (a root, a limit or null, the adds, and a snapshot after each count of `after`).
// Every text is invented; the files stand in a tree of the probe's own.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { buildImportedClaudeTaskFile, buildImportedClaudeTaskId } = await import(`${SERVICES}/session/claude-native/buildImportedClaudeTaskFile.ts`);
const { readJsonLinesFile, readJsonLinesFileHead } = await import(`${SERVICES}/session/claude-native/sessionHistoryJsonl.ts`);
const { createStorageUsageAccumulator } = await import(`${SERVICES}/storage/domain/usageAggregate.ts`);

const SCRATCH = "/path/to/polybius-dev/target/t26/probe-scratch/import_usage";
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const mode = process.argv[2];
const rows = [];

// The ids.
const id = (workspacePath, sessionId) => rows.push({ kind: "id", workspacePath, sessionId, answer: buildImportedClaudeTaskId(workspacePath, sessionId) });

// The files.
const message = (role, content, more = {}) => ({ role, content, timestamp: 5, ...more });
const SOURCE = {
  provider: "claude", sessionId: "s-1", workspacePath: "/work/a", sourcePath: "/from/s-1.jsonl",
  createdAt: 100, updatedAt: 200, title: "A title", model: "model-a", status: "completed", migrationSource: "claudeCode",
  messages: [message("user", "First question", { id: "m1", model: "model-a" }), message("assistant", "An answer", { model: "model-b", thought: "why" })],
};
const build = (name, change = {}, filterPaths = null, override = null) => {
  const source = { ...SOURCE, ...change };
  for (const key of Object.keys(source)) if (source[key] === undefined) delete source[key];
  const row = { kind: "build", name, source, filterPaths, override, value: null, error: null };
  try {
    const value = buildImportedClaudeTaskFile(source, filterPaths ?? undefined, override ?? undefined);
    if (UUID.test(value.meta?.traceId)) value.meta.traceId = "TRACE";
    row.value = value;
  } catch (error) {
    row.error = error.message;
  }
  rows.push(row);
};

// The lines.
const bytes = (text) => Buffer.from(text, "utf8");
const lines = async (name, content, limits, place = "file") => {
  const path = `${SCRATCH}/${name}`;
  if (place === "file") writeFileSync(path, content);
  if (place === "directory") mkdirSync(path, { recursive: true });
  for (const max of [null, ...limits]) {
    const row = { kind: "lines", name, place, hex: place === "file" ? content.toString("hex") : null, max, value: null, error: null };
    try {
      row.value = max === null ? await readJsonLinesFile(path) : await readJsonLinesFileHead(path, max);
    } catch (error) {
      row.error = error.message.replaceAll(SCRATCH, "SCRATCH");
    }
    rows.push(row);
  }
};

// The usage.
const HOME_ROOT = { id: "home", path: "/root/one", hasCustomDataBaseDir: false };
const usage = (name, adds, { spec = HOME_ROOT, max = null, volume = null, after = [adds.length] } = {}) => {
  const accumulator = createStorageUsageAccumulator(spec, max === null ? undefined : { maxEntriesPerCategory: max });
  const answers = [];
  for (let count = 0; count <= adds.length; count += 1) {
    if (count > 0) accumulator.add({ relativePath: adds[count - 1][0], bytes: adds[count - 1][1], mtimeMs: 0 });
    if (after.includes(count)) answers.push(accumulator.snapshot(volume));
  }
  rows.push({ kind: "usage", name, spec, max, volume, adds, after, answers });
};

mkdirSync(SCRATCH, { recursive: true });
id("/work/a", "s-1");
build("plain");
await lines("plain", bytes('{"a":"b","n":1}\n{"a":"c"}\n'), [1, 16]);
await lines("separator-in-a-text", bytes('{"a":"b\u2028c"}\n{"n":2}\n'), [16]);
usage("ties", [["backup/b/x", 5], ["backup/a/x", 5], ["backup/B/x", 5], ["logs/x", 1]]);

if (mode === "record") {
  id("", "");
  id("", "s-1");
  id("/", "s-1");
  id("/work/a/", "s-1");
  id("/work/a b", "s-1");
  id(" /work/a", "s-1");
  id("/work/./a", "s-1");
  id("/Work/A", "s-1");
  id("C:\\work\\a", "s-1");
  id("/work/e\u0301", "s-1");
  id("/work/\u00e9", "s-1");
  id("/work/\u4e2d", "s-1");
  id("/work/\u{20000}", "s-1");
  id("/work/a\nb", "s-1");
  id("remote:ssh:box.test:22:kim:/work/a", "s-1");
  id("/work/a:s", "1");
  id("/work/a", "s:1");
  id("/work/a", "");

  build("title-with-blanks", { title: " \ufeff A title\u0085 \n" });
  build("title-blank", { title: " \t\ufeff" });
  build("title-next-line-alone", { title: "\u0085" });
  build("no-title", { title: undefined });
  build("no-title-first-user-message-blank", { title: undefined, messages: [message("assistant", "Before"), message("user", " \n"), message("user", "The second one asks\nmore")] });
  build("no-title-no-user-message", { title: undefined, messages: [message("assistant", "Alone")] });
  build("no-title-long-message", { title: undefined, messages: [message("user", "word ".repeat(60))] });
  build("no-message", { messages: [] });
  build("no-model", { model: undefined }, []);
  build("empty-model", { model: "" }, []);
  build("nothing-filtered", {}, []);
  build("other-paths-filtered", {}, ["meta.title", "messages[].thought", "messages[].id"]);
  build("override", {}, null, "task-9");
  build("override-empty", {}, null, "");
  build("updated-before-created", { createdAt: 300, updatedAt: 200 });
  build("times-zero-and-negative", { createdAt: 0, updatedAt: -5 });

  await lines("carriage-returns", bytes('{"n":1}\r\n{"n":2}\r\n'), [1, 2, 3]);
  await lines("lone-carriage-return", bytes('{"n":1}\r{"n":2}\n'), [1, 16]);
  await lines("carriage-return-inside-a-value", bytes('{"n":\r1}\n{"n":2}'), [16]);
  await lines("paragraph-separator-in-a-text", bytes('{"a":"b\u2029c"}\n'), [16]);
  await lines("next-line-in-a-text", bytes('{"a":"b\u0085c\\u2028"}\n'), [16]);
  await lines("blank-lines", bytes('\n  \n{"n":1}\n\t\n\ufeff\n{"n":2}\n\n'), [1, 2, 16]);
  await lines("blank-lines-then-broken", bytes('\n\n{"n":1}\n\n{"n":\n'), [1, 2, 16]);
  await lines("broken-first", bytes('a\n{"n":2}\n'), [1, 16]);
  await lines("byte-order-mark", bytes('\ufeff{"n":1}\n{"n":2}\n'), [16]);
  await lines("no-newline-at-the-end", bytes('{"n":1}\n{"n":2}'), [2, 16]);
  await lines("not-objects", bytes('null\n1\n"a"\n[1,2]\ntrue\n-0\n1e400\n'), [2, 16]);
  await lines("spaces-around", bytes('  {"n":1}  \n\u00a0{"n":2}\n'), [1, 16]);
  await lines("twice-the-same-key", bytes('{"b":1,"a":2,"b":3,"1":4}\n'), [16]);
  await lines("lone-surrogate", bytes('{"a":"\\ud800"}\n'), [16]);
  await lines("not-utf-8", Buffer.concat([bytes('{"a":"'), Buffer.from([0xff, 0xe4, 0xb8]), bytes('"}\n')]), [16]);
  await lines("empty", bytes(""), [0, 16]);
  await lines("limit-of-none", bytes("a\n"), [0]);
  await lines("missing", null, [0, 16], "missing");
  await lines("directory", null, [0, 16], "directory");

  usage("folds-into-every-category", [["cli/debug/model-io-a.jsonl", 30], ["cli/debug/model-io-b.jsonl", 70], ["backup/one/x", 5], ["backup/one/y", 5]]);
  const five = [0, 1, 2, 3, 4].map((index) => [`cli/debug/model-io-${index}.jsonl`, index + 1]);
  for (const max of [0, 1, 2, 4, 5, 6]) usage(`limit-${max}`, five, { max });
  usage("root-and-volume", [], { volume: { deviceId: "9", mountPoint: "/", totalBytes: 10, freeBytes: 1 } });
  usage("snapshots-between", five, { after: [0, 1, 3, 5], max: 2 });
  usage("default-limit", Array.from({ length: 102 }, (_, index) => [`backup/n${index}/x`, 7]));
  usage("ties-by-the-collation", ["b", "A", "a", "\u00e9", "e", "f", "n10", "n9", "_x", "-x", "\u4e2d", "Z"].map((name) => [`backup/${name}/x`, 1]));
  usage("ties-that-the-collation-calls-equal", [["backup/e\u0301/x", 1], ["backup/\u00e9/x", 1], ["backup/a\u200d/x", 1], ["backup/a/x", 1]]);
  usage("no-bytes", [["backup/b/x", 0], ["backup/a/x", 0], ["backup/a/y", 0]]);
  usage("entry-named-as-the-rest", [["backup/\u2026/x", 9], ["\u2026", 9], ["backup/a/x", 1]], { max: 1 });
  const custom = [["v2/logs/a", 1], ["v2/crash/live/a", 2], ["logs/a", 4], ["", 8]];
  usage("custom-data-directory", custom, { spec: { ...HOME_ROOT, hasCustomDataBaseDir: true } });
  usage("no-custom-data-directory", custom);
}

const ascii = (row) => JSON.stringify(row).replace(/[^ -~]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (mode === "small") {
  for (const row of rows) {
    console.log(row.kind, row.name ?? row.answer, "max", row.max, "error", ascii(row.error ?? null), "keys", Object.keys(row.value?.meta ?? {}).join(), "count", Array.isArray(row.value) ? row.value.length : "-");
  }
} else if (mode === "record") {
  const out = fileURLToPath(new URL("./import_usage_probe.out", import.meta.url));
  const text = rows.map((row) => `${ascii(row)}\n`).join("");
  const names = rows.map((row) => `${row.kind} ${row.name ?? JSON.stringify([row.workspacePath, row.sessionId])} ${row.max}`);
  if (existsSync(out) || /[^\n -~]/.test(text) || text.includes("1TB") || new Set(names).size !== names.length) {
    console.log("REFUSED: the record stands, a character outside ASCII, a path of the machine, or a name twice");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length, "bytes", text.length, ["id", "build", "lines", "usage"].map((kind) => `${kind} ${rows.filter((row) => row.kind === kind).length}`).join(", "));
}
