// Rows of packages/services/src/task-facts/index.ts, over a store and a source that are doubles in
// memory. Every id, path and title is INVENTED. No program is started, no session is renamed or
// deleted, nothing is opened but the record.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/task_facts_index_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/task_facts_index_probe.ts record
//
// A row holds what a case is given (`given`), the calls in their order (`calls`) and how each
// operation ended (`ends`). A trace id of the form of a UUID is the token UUID.
//
// A FAULT OF THIS PROBE: its summaries carry the phase `idle`, which the protocol does not have;
// neither the original's `ingest` nor the port's reads the phase, so the record is not taken again.
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const RECORD = `${import.meta.dir}/task_facts_index_probe.out`;
const { createTaskFacts } = await import(`${PACKAGES}/services/src/task-facts/index.ts`);

type Row = Record<string, any>;
const rows: Row[] = [];
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const plain = (value: unknown): any =>
  value === undefined
    ? null
    : JSON.parse(
        JSON.stringify(value, (key, member) =>
          key === "traceId" && UUID.test(member) ? "UUID" : member,
        ),
      );
const workspaceOf = (target: Row): Row =>
  plain({ workspacePath: target.workspacePath, workspaceIdentity: target.workspaceIdentity });
const taskOf = (target: Row): Row => ({ ...workspaceOf(target), taskId: target.taskId });

class DoubleRefused extends Error {}

/** A gate that one call of the source waits at. */
const gate = (): { open: () => void; passed: Promise<void> } => {
  let open!: () => void;
  const passed = new Promise<void>((resolve) => {
    open = resolve;
  });
  return { open, passed };
};

/** The doubles of one case. `at` waits before the source answers its call of that number. */
const doubles = (given: Row, at: (call: number) => Promise<void> = async () => {}) => {
  const calls: Row[] = [];
  const counts: Record<string, number> = {};
  const stored = new Map<string, Row>();
  const pending = new Map<string, number>();
  const unread = new Set<string>();
  const known: Row[] =
    given.many === undefined
      ? (given.stored ?? [])
      : Array.from({ length: given.many }, (_, index) => ({ taskId: `s${index}` }));
  for (const { handoffPending, unread: hidden, ...meta } of known) {
    stored.set(meta.taskId, {
      traceId: "trace", title: "Old", workspacePath: "/repo", createdAt: 1, updatedAt: 2,
      mode: "default", provider: "glm", ...meta,
    });
    pending.set(meta.taskId, handoffPending ?? 0);
    if (hidden) unread.add(meta.taskId);
  }
  const answers: Row[] = [...(given.answers ?? [])];
  const play = async (op: Row): Promise<any> => {
    if (op.do === "ingest") return port.ingest(op.target, structuredClone(op.summary));
    if (op.do === "removed") return port.removed(op.target);
    if (op.do === "refresh") return port.refresh(op.target);
    if (op.do === "mutate") return port.mutate(op.target, op.intent);
    if (op.do === "reconcile")
      return port.reconcile(op.target, new Set(op.present ?? []), () => {
        counts.stillCurrent = (counts.stillCurrent ?? 0) + 1;
        const answer = given.currentFor === undefined || counts.stillCurrent <= given.currentFor;
        calls.push({ call: "stillCurrent", answer });
        return answer;
      });
    throw new Error("a case names no operation");
  };
  const ends: Row[] = [];
  const run = async (op: Row): Promise<void> => {
    try {
      const value = plain(await play(op));
      ends.push({ op: op.do, value });
    } catch (error) {
      const own = error instanceof DoubleRefused;
      ends.push({ op: op.do, error: own ? "the double's" : (error as Error).constructor.name });
    }
  };
  /** Counts a call, notes it, and does what the case hangs on it. */
  const note = async (name: string, more: Row): Promise<number> => {
    const call = (counts[name] = (counts[name] ?? 0) + 1);
    calls.push({ call: name, ...plain(more) });
    const hung = given.on?.[`${name}#${call}`];
    for (const op of hung?.ops ?? []) await run(op);
    if (hung?.fail) throw new DoubleRefused("refused");
    return call;
  };
  const store = {
    async applyCliFacts(facts: Row) {
      await note("applyCliFacts", { facts });
      const { status: _, ...before } = stored.get(facts.meta.taskId) ?? {};
      const meta = plain({ ...before, ...facts.meta });
      const outcome = facts.lastOutcome;
      if (outcome) meta.status = outcome === "error" ? "error" : "completed";
      if (facts.deleted) stored.delete(meta.taskId);
      else stored.set(meta.taskId, meta);
      return structuredClone(meta);
    },
    async applyCliDeletion(target: Row) {
      await note("applyCliDeletion", { target: taskOf(target) });
      stored.delete(target.taskId);
    },
    async markCliOrphan(target: Row) {
      await note("markCliOrphan", { target: taskOf(target) });
    },
    async listReconciliationRows(target: Row) {
      await note("listReconciliationRows", { target: workspaceOf(target) });
      return [...stored.values()].map((meta) => ({
        meta: structuredClone(meta),
        handoffPending: pending.get(meta.taskId) ?? 0,
      }));
    },
    async getTaskMeta(target: Row) {
      await note("getTaskMeta", { target: taskOf(target) });
      const meta = unread.has(target.taskId) ? undefined : stored.get(target.taskId);
      return meta ? structuredClone(meta) : null;
    },
  };
  const source = {
    async reconcile(target: Row, ids: string[]) {
      const asked =
        ids.length <= 4 ? { ids } : { first: ids[0], last: ids[ids.length - 1], count: ids.length };
      const answer = answers.shift();
      const call = await note("reconcile", { target: workspaceOf(target), ...asked });
      await at(call);
      if (!answer) throw new Error("a case has too few answers");
      return structuredClone(answer);
    },
    async execute(target: Row, intent: Row) {
      await note("execute", { target: taskOf(target), intent });
    },
  };
  const changed = (change: Row): void => {
    const call = (counts.changed = (counts.changed ?? 0) + 1);
    calls.push({ call: "changed", ...plain({ ...change, target: taskOf(change.target) }) });
    if (given.on?.[`changed#${call}`]?.fail) throw new DoubleRefused("refused");
  };
  const port = createTaskFacts({ store, source, changed });
  return { calls, ends, run };
};

const add = async (kind: string, name: string, given: Row): Promise<void> => {
  const { calls, ends, run } = doubles(given);
  for (const op of given.ops) await run(op);
  rows.push({ kind, name, given, calls, ends });
};

/** Two refreshes of one task in flight at once; `given.release` says whose answer comes first. */
const overlap = async (name: string, given: Row): Promise<void> => {
  const gates = [gate(), gate()];
  const reached = [gate(), gate()];
  const { calls, ends, run } = doubles(given, async (call) => {
    reached[call - 1]!.open();
    await gates[call - 1]!.passed;
  });
  const flights: Promise<void>[] = [];
  for (const [index, op] of given.ops.entries()) {
    flights.push(run(op));
    await reached[index]!.passed;
  }
  for (const index of given.release) {
    gates[index]!.open();
    await flights[index];
  }
  rows.push({ kind: "overlap", name, given, calls, ends });
};

const repo = { workspacePath: "/repo" };
const task = (taskId: string, workspace: Row = repo): Row => ({ ...workspace, taskId });
const summary = (sessionId: string, more: Row = {}): Row => ({
  sessionId, workspaceId: "/repo", title: "Streamed", createdAt: 1, lastActivityAt: 9,
  phase: "idle", sessionEnded: false, hasBackgroundWork: false, ...more,
});
const fact = (sessionId: string, more: Row = {}): Row => ({
  sessionId, exists: true, deleted: false, title: "Old", titleSource: "generated", createdAt: 1,
  updatedAt: 2, ...more,
});
const missing = (sessionId: string): Row => ({ sessionId, exists: false, deleted: false });
const ingest = (sessionId: string, more: Row = {}, target: Row = repo): Row => ({
  do: "ingest", target, summary: summary(sessionId, more),
});
const refresh = (target: Row): Row => ({ do: "refresh", target });
const reconcile = (present: string[] = [], target: Row = repo): Row => ({
  do: "reconcile", target, present,
});
const FAIL = { fail: true };

// What a frame of the stream becomes.
await add("ingest", "least", { ops: [ingest("a")] });
for (const lastOutcome of ["completed", "error", "interrupted"])
  await add("ingest", `outcome-${lastOutcome}`, { ops: [ingest("a", { lastOutcome })] });
for (const titleSource of ["custom", "default", "generated"])
  await add("ingest", `title-${titleSource}`, { ops: [ingest("a", { titleSource })] });
await add("ingest", "parent", { ops: [ingest("a", { parentSessionId: "p" })] });
await add("ingest", "parent-empty", { ops: [ingest("a", { parentSessionId: "" })] });
await add("ingest", "phase-error-without-outcome", { ops: [ingest("a", { phase: "error" })] });
await add("ingest", "identity", {
  ops: [ingest("a", {}, { workspacePath: "/repo", workspaceIdentity: "host:/repo" })],
});
await add("ingest", "known", { stored: [{ taskId: "a", status: "error" }], ops: [ingest("a")] });
await add("ingest", "store-fails", {
  on: { "applyCliFacts#1": FAIL }, ops: [ingest("a"), ingest("a")],
});

// A removal.
await add("removed", "known", { stored: [{ taskId: "a" }], ops: [{ do: "removed", target: task("a") }] });
await add("removed", "store-fails", {
  stored: [{ taskId: "a" }], on: { "applyCliDeletion#1": FAIL },
  ops: [{ do: "removed", target: task("a") }],
});

// A refresh of one task.
const known = [{ taskId: "a" }];
const late = { sessions: [fact("a", { title: "Late", updatedAt: 5, lastOutcome: "completed" })] };
const one = refresh(task("a"));
await add("refresh", "exists", { stored: known, answers: [late], ops: [one] });
await add("refresh", "new", { answers: [late], ops: [one] });
await add("refresh", "missing", { stored: known, answers: [{ sessions: [missing("a")] }], ops: [one] });
await add("refresh", "deleted", {
  stored: known, answers: [{ sessions: [fact("a", { deleted: true })] }], ops: [one],
});
await add("refresh", "no-answer", { stored: known, answers: [{ sessions: [] }], ops: [one] });
await add("refresh", "another-beside", {
  stored: known, answers: [{ sessions: [fact("b"), ...late.sessions] }], ops: [one],
});
await add("refresh", "source-fails-then-works", {
  stored: known, answers: [late, late], on: { "reconcile#1": FAIL }, ops: [one, one],
});
await add("refresh", "write-fails", {
  stored: known, answers: [late], on: { "applyCliFacts#1": FAIL }, ops: [one],
});
await add("refresh", "orphan-fails", {
  stored: known, answers: [{ sessions: [missing("a")] }], on: { "markCliOrphan#1": FAIL }, ops: [one],
});
await add("refresh", "read-fails", {
  stored: known, answers: [late], on: { "getTaskMeta#1": FAIL }, ops: [one],
});
const during = async (name: string, ops: Row[], more: Row = {}): Promise<void> =>
  add("refresh", `during-${name}`, {
    stored: known, answers: [late, late], on: { "reconcile#1": { ops } }, ops: [one], ...more,
  });
await during("ingest", [ingest("a")]);
await during("failed-ingest", [ingest("a")], {
  on: { "reconcile#1": { ops: [ingest("a")] }, "applyCliFacts#1": FAIL },
});
await during("removed", [{ do: "removed", target: task("a") }]);
await during("refresh", [one]);
await during("ingest-of-another", [ingest("b")]);
const hosted = { workspacePath: "/repo", workspaceIdentity: "host:/repo" };
await during("ingest-of-another-host", [ingest("a", {}, hosted)]);
await during("ingest-of-one-identity-elsewhere", [ingest("a", {}, { ...hosted, workspacePath: "/moved" })], {
  ops: [refresh(task("a", hosted))],
});
await during("ingest-identity-is-the-path", [ingest("a", {}, { workspacePath: "/x", workspaceIdentity: "/repo" })]);

// Two refreshes in flight.
const newer = { sessions: [fact("a", { title: "Newer", updatedAt: 7 })] };
await overlap("older-answers-first", { stored: known, answers: [late, newer], ops: [one, one], release: [0, 1] });
await overlap("newer-answers-first", { stored: known, answers: [late, newer], ops: [one, one], release: [1, 0] });

// A change that is asked of the agent.
const rename = { do: "mutate", target: task("a"), intent: { type: "rename", title: "Late" } };
const remove = { do: "mutate", target: task("a"), intent: { type: "delete" } };
const gone = { sessions: [fact("a", { deleted: true })] };
await add("mutate", "rename", { stored: known, answers: [late], ops: [rename] });
await add("mutate", "delete", { stored: known, answers: [gone], ops: [remove] });
await add("mutate", "rename-unknown", { answers: [{ sessions: [] }], ops: [rename] });
await add("mutate", "execute-fails", { stored: known, on: { "execute#1": FAIL }, ops: [rename] });
await add("mutate", "source-fails-behind-it", {
  stored: known, answers: [late], on: { "reconcile#1": FAIL }, ops: [rename],
});
await add("mutate", "ingest-during-its-refresh", {
  stored: known, answers: [late], on: { "reconcile#1": { ops: [ingest("a")] } }, ops: [rename],
});

// A reconciliation of a workspace.
const whole = async (name: string, given: Row): Promise<void> =>
  add("reconcile", name, { ops: [reconcile()], ...given });
await whole("no-rows", {});
await whole("identity", { stored: known, answers: [{ sessions: [missing("a")] }], ops: [reconcile([], hosted)] });
await whole("missing", { stored: known, answers: [{ sessions: [missing("a")] }] });
await whole("unchanged", { stored: known, answers: [{ sessions: [fact("a")] }] });
await whole("title-changed", { stored: known, answers: [{ sessions: [fact("a", { title: "New" })] }] });
await whole("time-changed", { stored: known, answers: [{ sessions: [fact("a", { updatedAt: 3 })] }] });
await whole("status-changed", { stored: known, answers: [{ sessions: [fact("a", { lastOutcome: "error" })] }] });
await whole("status-taken-away", {
  stored: [{ taskId: "a", status: "completed" }], answers: [{ sessions: [fact("a")] }],
});
await whole("not-read-before", { stored: [{ taskId: "a", unread: true }], answers: [{ sessions: [fact("a")] }] });
await whole("deleted", { stored: known, answers: [gone] });
await whole("not-in-the-answer", { stored: known, answers: [{ sessions: [] }] });
for (const handoffPending of [0, 1, 2, 3, 4, 5, 6, 7, 8])
  for (const present of [[], ["a"]])
    await whole(`bits-${handoffPending}-${present.length ? "present" : "absent"}`, {
      stored: [{ taskId: "a", title: "Mine", handoffPending }],
      answers: [{ sessions: [fact("a")] }, { sessions: [fact("a", { title: "Mine" })] }],
      ops: [reconcile(present)],
    });
const waiting = [{ taskId: "a", title: "Mine", handoffPending: 2 }, { taskId: "b" }];
const both = { sessions: [fact("a"), fact("b", { title: "New" })] };
const confirmed = { sessions: [fact("a", { title: "Mine", updatedAt: 4 })] };
await whole("pending-and-missing", { stored: waiting, answers: [{ sessions: [missing("a")] }] });
await whole("pending-and-deleted", { stored: waiting, answers: [gone] });
await whole("confirmed-goes-last", { stored: waiting, answers: [both, confirmed] });
await whole("confirmed-without-it", { stored: waiting, answers: [both, { sessions: [] }] });
await whole("one-session-twice", {
  stored: waiting, answers: [{ sessions: [fact("a"), fact("a")] }, confirmed],
});
for (let currentFor = 0; currentFor <= 11; currentFor += 1)
  await whole(`current-for-${currentFor}`, { stored: waiting, answers: [both, confirmed], currentFor });
await whole("not-asked-for", { stored: waiting, answers: [{ sessions: [fact("a"), fact("x")] }] });
await whole("not-asked-for-missing", { stored: known, answers: [{ sessions: [missing("x")] }] });
await whole("not-asked-for-deleted", {
  stored: known, answers: [{ sessions: [fact("x", { deleted: true })] }],
});
await whole("list-fails", { stored: known, on: { "listReconciliationRows#1": FAIL } });
await whole("source-fails", { stored: known, answers: [both], on: { "reconcile#1": FAIL } });
await whole("confirm-fails", { stored: waiting, answers: [both, confirmed], on: { "reconcile#2": FAIL } });
await whole("second-execute-fails", {
  stored: [{ taskId: "a", handoffPending: 1 }, { taskId: "b", handoffPending: 1 }],
  answers: [both], on: { "execute#2": FAIL },
});
await whole("write-fails", { stored: waiting, answers: [both, confirmed], on: { "applyCliFacts#1": FAIL } });
await whole("ingest-while-the-source-answers", {
  stored: known, answers: [{ sessions: [fact("a")] }], on: { "reconcile#1": { ops: [ingest("a")] } },
});
await whole("ingest-between-read-and-write", {
  stored: known, answers: [{ sessions: [fact("a")] }], on: { "getTaskMeta#1": { ops: [ingest("a")] } },
});
for (const many of [255, 256, 257, 513])
  await whole(`many-${many}`, { many, answers: [{ sessions: [] }, { sessions: [] }, { sessions: [] }] });
await whole("many-lost-behind-the-first", {
  many: 513, answers: [{ sessions: [] }, { sessions: [] }], currentFor: 2,
});

// A listener that fails: the port's listener answers nothing, so its test is one of its own.
await add("listener", "fails-in-removed", {
  stored: known, on: { "changed#1": FAIL }, ops: [{ do: "removed", target: task("a") }],
});
await add("listener", "fails-in-mutate", {
  stored: known, answers: [late], on: { "changed#1": FAIL }, ops: [rename],
});
await add("listener", "fails-in-reconcile", {
  stored: waiting, answers: [both, confirmed], on: { "changed#1": FAIL }, ops: [reconcile()],
});

const names = new Set(rows.map((row) => `${row.kind}/${row.name}`));
if (names.size !== rows.length) throw new Error("two rows have one name");
// The doubles' own complaints are errors of the class Error; the original throws none of its own.
const wrong = rows.filter((row) => row.ends.some((end: Row) => end.error === "Error"));
if (wrong.length) throw new Error(`a case is wrong: ${wrong.map((row) => row.name).join(" ")}`);
const lines = rows.map((row) => JSON.stringify(row));
if (lines.some((line) => /[^\x20-\x7e]|a case |home/.test(line))) throw new Error("a row is not clean");
const counts: Record<string, number> = {};
for (const row of rows) counts[row.kind] = (counts[row.kind] ?? 0) + 1;

if (process.argv[2] === "record") {
  if (existsSync(RECORD)) throw new Error("the record stands already");
  const meta = {
    kind: "meta", original: "packages/services/src/task-facts/index.ts", bun: Bun.version, counts,
    doubles: "the store and the source are the probe's own; what they answer is its choice",
  };
  writeFileSync(RECORD, `${[JSON.stringify(meta), ...lines].join("\n")}\n`);
  console.log(`written: ${lines.length + 1} rows`);
} else {
  const small = Object.keys(counts).map((kind) => {
    const row = rows.find((one) => one.kind === kind)!;
    const called = row.calls.map((call: Row) => call.call).join(",");
    return `${kind}=${counts[kind]} [${called}]`;
  });
  console.log(small.join(" "));
}
