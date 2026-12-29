// What services/src/session/fileChangeTracker.ts answers, call by call. It opens no file: every path
// and every content is invented.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/file_change_tracker_probe.mjs small CASE
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/file_change_tracker_probe.mjs record
//
// A row of kind `script` is played by the port as it stands; one of kind `difference` holds an
// answer that the port gives otherwise; one of kind `unplayable` hands in a number that the port's
// type does not hold. `@UNDEFINED@` stands for undefined, a Map is the list of its
// entries, a number that JSON does not hold is its name.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./file_change_tracker_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services";
const { SessionFileChangeTracker } = await import(`${SERVICES}/src/session/fileChangeTracker.ts`);
const rows = [{ kind: "meta", node: process.version }];

const plain = (value) => {
  if (value === undefined) return "@UNDEFINED@";
  if (typeof value === "number" && !Number.isFinite(value)) return String(value);
  if (value instanceof Map) return [...value].map((entry) => entry.map(plain));
  if (Array.isArray(value)) return value.map(plain);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, plain(member)]));
  }
  return value;
};

const calls = {
  turn: (tracker) => tracker.newTurn(),
  record: (tracker, step) => tracker.record(step.path, step.before, step.after),
  changes: (tracker, step) => tracker.getChangesForTurn(step.turn),
  after: (tracker, step) => tracker.getChangesAfterTurn(step.turn),
  state: (tracker, step) => tracker.getFileStateForTurn(step.turn),
  set: (tracker, step) => tracker.setFileStateForTurn(step.turn, step.state),
  rewind: (tracker, step) => tracker.getRewindOperations(step.turn),
  all: (tracker) => tracker.getAllChangedFiles(),
  current: (tracker) => tracker.getCurrentTurnIndex(),
  restore: (tracker, step) => tracker.restoreCurrentTurnIndex(step.turn),
  count: (tracker) => tracker.getTurnCount(),
  serialize: (tracker) => tracker.serialize(),
  truncate: (tracker, step) => tracker.truncateAfterTurn(step.turn),
};

const turn = { op: "turn" };
const record = (path, before, after) => ({ op: "record", path, before, after });
const at = (op, index) => ({ op, turn: index });
const set = (index, state) => ({ op: "set", turn: index, state });
const all = { op: "all" };
const current = { op: "current" };
const count = { op: "count" };
const serialize = { op: "serialize" };
const look = (...turns) => [
  ...turns.flatMap((index) => ["changes", "after", "state", "rewind"].map((op) => at(op, index))),
  all, current, count, serialize,
];

function play(kind, name, steps, data) {
  const given = plain(data ?? null);
  const tracker = data ? SessionFileChangeTracker.deserialize(data) : new SessionFileChangeTracker();
  // What a call has answered, as it stands at once and again when the script is over.
  const answers = [];
  const played = steps.map((step) => {
    const row = plain(step);
    try {
      const answer = calls[step.op](tracker, step);
      answers.push(answer);
      row.answer = plain(answer);
    } catch (error) {
      answers.push(undefined);
      row.threw = `${error.name}: ${error.message}`;
    }
    return row;
  });
  const changed = played.flatMap((row, index) =>
    "answer" in row && JSON.stringify(row.answer) !== JSON.stringify(plain(answers[index])) ? [index] : [],
  );
  rows.push({ kind, case: name, data: given, steps: played, changedLater: changed });
}

const snapshot = (path, beforeContent, afterContent, more = {}) => ({ path, beforeContent, afterContent, writeCount: 1, ...more });
const refs = [{ field: "afterContent", refId: "ref-1", hash: "hash-1", fullBytes: 9000, previewBytes: 4 }];

// The cases of the original's own test.
play("script", "one-write", [turn, record("/a.ts", "old", "new"), ...look(0)]);
play("script", "one-file-twice", [turn, record("/a.ts", "v0", "v1"), record("/a.ts", "v1", "v2"), record("/a.ts", "v2", "v3"), at("changes", 0)]);
play("script", "a-new-file", [turn, record("/new.ts", null, "content"), ...look(0)]);
play("script", "turns-apart", [turn, record("/a.ts", "a0", "a1"), turn, record("/a.ts", "a1", "a2"), record("/b.ts", null, "b1"), ...look(0, 1, 2)]);
play("script", "after-a-turn", [turn, record("/a.ts", "v0", "v1"), turn, record("/b.ts", null, "new"), turn, record("/c.ts", "old", "new"), ...look(-1, 0, 1, 2)]);
play("script", "rewind", [turn, record("/a.ts", "original", "v1"), turn, record("/a.ts", "v1", "v2"), record("/b.ts", null, "new-file"), turn, record("/a.ts", "v2", "v3"), ...look(-1, 0, 1, 2, 3)]);
play("script", "rewind-across-turns", [turn, record("/x.ts", null, "x"), turn, record("/a.ts", "origin", "v1"), turn, record("/a.ts", "v1", "v2"), ...look(-1, 0, 1)]);
play("script", "all-files", [turn, record("/a.ts", "v0", "v1"), turn, record("/a.ts", "v1", "v2"), record("/b.ts", null, "hello"), all]);
play("script", "no-turn-yet", [record("/a.ts", null, "a"), current, count, ...look(0)]);
play("script", "cursor-alone", [at("restore", 4), current, count, serialize, turn, record("/a.ts", null, "a"), ...look(4, 5)]);
play("script", "round-trip", look(0, 1), [
  { turnIndex: 0, snapshots: [snapshot("/a.ts", "v0", "v1", { writeCount: 2 })], fileState: "applied" },
  { turnIndex: 1, snapshots: [snapshot("/b.ts", null, "b")], fileState: "reverted" },
]);
play("script", "empty", look(0));
play("script", "empty-data", [...look(0), turn, current], []);
play("script", "truncate", [turn, record("/a.ts", "0", "1"), turn, record("/a.ts", "1", "2"), turn, record("/a.ts", "2", "3"), at("truncate", 1), ...look(0, 1, 2), turn]);
play("script", "truncate-all", [turn, record("/a.ts", "0", "1"), turn, at("truncate", -1), ...look(0), record("/b.ts", null, "b"), ...look(0)]);

// The order of the files and what is no file's content.
play("script", "order", [turn, record("/b", "b0", "b1"), record("/a", "a0", "a1"), record("/b", "b1", "b2"), record("10", null, "ten"), record("2", null, "two"), turn, record("/a", "a1", "a2"), record("/c", null, "c"), record("/b", "b2", "b3"), ...look(-1, 0)]);
play("script", "empty-texts", [turn, record("", "", ""), record("/a", "", "a"), record("/b", null, ""), turn, record("/a", "a", ""), ...look(-1, 0)]);
play("script", "a-later-before-is-lost", [turn, record("/a", null, "a1"), record("/a", "changed outside", "a2"), turn, record("/a", "changed again", "a3"), ...look(-1, 0)]);
play("script", "names-of-the-prototype", [turn, record("__proto__", null, "p"), record("constructor", "c0", "c1"), ...look(-1)]);

// The state of a turn.
play("script", "states", [turn, turn, set(0, "reverted"), at("state", 0), at("state", 1), at("state", 9), set(9, "reverted"), at("state", 9), record("/a", null, "a"), set(1, "reverted"), record("/a", "a", "b"), at("state", 1), set(0, "applied"), serialize]);

// The cursor.
play("script", "cursor-values", [turn, turn, ...[0, -7, 1, 3, 2].flatMap((value) => [at("restore", value), current]), turn, count, serialize]);
play("script", "cursor-before-any-turn", [at("restore", -7), current, at("restore", -1), current, turn]);
play("unplayable", "cursor-no-whole-number", [turn, turn, ...[NaN, Infinity, -Infinity, 1.9, 2.9, -0.5, -7.5].flatMap((value) => [at("restore", value), current]), turn]);
play("unplayable", "cursor-beyond-64-bits", [at("restore", 1e300), current, turn, turn, serialize]);
play("script", "cursor-ahead-of-the-turns", [turn, at("restore", 5), record("/a", null, "a"), ...look(0, 5), turn, at("truncate", 0), current]);

// What was saved.
play("script", "saved-states", look(0, 1, 2), [
  { turnIndex: 0, snapshots: [] },
  { turnIndex: 1, snapshots: [], fileState: null },
  { turnIndex: 2, snapshots: [], fileState: "reverted" },
]);
play("script", "saved-one-path-twice", look(-1, 0), [{ turnIndex: 0, snapshots: [snapshot("/a", "a0", "a1"), snapshot("/b", null, "b"), snapshot("/a", "a2", "a3", { writeCount: 7 })] }]);
play("script", "saved-one-turn-twice", [...look(-1, 0, 1), set(1, "reverted"), at("truncate", 0), serialize], [
  { turnIndex: 1, snapshots: [snapshot("/a", "a0", "a1")] },
  { turnIndex: 1, snapshots: [snapshot("/a", "a1", "a2"), snapshot("/b", null, "b")] },
  { turnIndex: 0, snapshots: [snapshot("/c", null, "c")] },
]);
play("script", "saved-out-of-order", [...look(-1, 0, 1, 2), record("/d", null, "d"), turn, serialize], [
  { turnIndex: 2, snapshots: [snapshot("/a", "a1", "a2")] },
  { turnIndex: 0, snapshots: [snapshot("/a", "a0", "a1"), snapshot("/b", null, "b")] },
  { turnIndex: 1, snapshots: [snapshot("/b", "b", "b2")] },
]);
play("script", "saved-members-without-a-name", [...look(0), record("/a", "x", "a2"), record("/b", null, "b"), serialize], [
  { turnIndex: 0, snapshots: [snapshot("/a", "a0", "a1", { contentRefs: refs, later: { deep: [null, 1.5] } })], fileState: "applied", unknown: true },
]);
const three = [{ path: "/absent", afterContent: "x1", writeCount: 1 }, snapshot("/null", null, "n1"), snapshot("/text", "t0", "t1")];
play("script", "saved-before-absent-null-text", look(-1, 0), [{ turnIndex: 0, snapshots: three }]);
play("script", "saved-before-absent-then-written", [record("/absent", "x1", "x2"), turn, record("/absent", null, "x3"), record("/null", "n1", "n2"), ...look(-1, 0, 1)], [{ turnIndex: 0, snapshots: three }]);
play("script", "saved-before-absent-after-a-text", look(-1, 0, 1), [
  { turnIndex: 0, snapshots: [snapshot("/text", "t0", "t1")] },
  { turnIndex: 1, snapshots: three },
  { turnIndex: 2, snapshots: [snapshot("/absent", "x1", "x2"), { path: "/text", afterContent: "t2", writeCount: 1 }] },
]);
play("script", "saved-turn-below-zero", [...look(-3), turn], [{ turnIndex: -3, snapshots: [snapshot("/a", null, "a")] }]);

// What the port answers otherwise.
play("difference", "a-write-behind-a-cursor-alone", [at("restore", 4), record("/a.ts", "a0", "a1"), current, count, serialize]);
play("difference", "a-write-behind-a-cursor-over-empty-data", [at("restore", 0), record("/a.ts", "a0", "a1"), serialize], []);
play("difference", "live-answers", [turn, record("/a", "a0", "a1"), at("changes", 0), at("after", -1), serialize, record("/a", "a1", "a2"), at("changes", 0)]);
play("difference", "saved-turn-not-whole", [...look(0, 1), turn], [{ turnIndex: 1.5, snapshots: [snapshot("/a", null, "a")] }]);

const [mode, wanted] = process.argv.slice(2);
const text = rows.map((row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)).join("\n");
if (mode === "small") {
  const row = rows.find((candidate) => candidate.case === wanted);
  const steps = row.steps.slice(0, 8).map((step) => `${step.op} ${JSON.stringify(step.answer ?? step.threw)}`);
  console.log(`${row.kind} ${row.steps.length} steps, changed later ${JSON.stringify(row.changedLater)}\n${steps.join("\n")}`);
} else if (mode === "record" && !taken) {
  writeFileSync(out, `${text}\n`);
  console.log(`${rows.length} rows written`);
} else {
  console.log("nothing written: the mode is small CASE or record, and a record is written once");
}
