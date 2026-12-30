// Rows of packages/services/src/task-facts/repairSubagentTaskIndex.ts, over an index of tasks and an
// agent that are doubles in memory. Every id and path is INVENTED. No program is started, no row of
// a real index is read or removed, nothing is opened but the record.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/repair_subagent_task_index_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/repair_subagent_task_index_probe.ts record
//
// `given`: the target, the visible ids, the ids of the index, what the agent answers to each of its
// calls (a kind or an identity that is absent is null), the numbers of the calls of `isCurrent` that
// answer no (counted from 1), and the call that fails (its name and its number). `calls`: every call
// in its order. `end`: "done", or the text of the error.
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const RECORD = `${import.meta.dir}/repair_subagent_task_index_probe.out`;
const { repairSubagentTaskIndex } = await import(
  `${PACKAGES}/services/src/task-facts/repairSubagentTaskIndex.ts`
);

type Workspace = { path: string; identity: string | null };
type Session = { id: string; kind: string | null; workspace: Workspace };
type Given = {
  target: Workspace;
  visible: string[];
  index: string[];
  answers: Session[][];
  no: number[];
  fails: { call: string; number: number } | null;
};

const ONE: Workspace = { path: "/work/one", identity: null };
const HOST: Workspace = { path: "/work/one", identity: "host-1" };
const CHILD = "subagent_child";

/** An absent member is absent for the original, never undefined. */
const original = (workspace: Workspace) => ({
  workspacePath: workspace.path,
  ...(workspace.identity === null ? {} : { workspaceIdentity: workspace.identity }),
});
const shown = (value: any): Workspace => ({
  path: value.workspacePath,
  identity: value.workspaceIdentity ?? null,
});
const session = (id: string, kind: string | null = CHILD, workspace = ONE): Session => ({
  id,
  kind,
  workspace,
});
const ids = (count: number): string[] => Array.from({ length: count }, (_, at) => `s${at + 1}`);

const play = async (name: string, more: Partial<Given>) => {
  const given: Given = {
    target: ONE,
    visible: [],
    index: [],
    answers: [],
    no: [],
    fails: null,
    ...more,
  };
  const calls: any[] = [];
  const count = (call: string) => calls.filter((made) => made.call === call).length;
  const note = (call: string, rest: object = {}) => {
    calls.push({ call, ...rest });
    if (given.fails?.call === call && given.fails.number === count(call)) {
      throw new Error(`the double's ${call}`);
    }
  };
  let end = "done";
  try {
    await repairSubagentTaskIndex({
      target: original(given.target),
      visibleSessionIds: new Set(given.visible),
      taskIndexRepo: {
        listTaskMetas: async (target: any) => {
          note("list", { workspace: shown(target) });
          return given.index.map((taskId) => ({ taskId }));
        },
        removeSubagentIndexRow: async (target: any) => {
          note("remove", { workspace: shown(target), id: target.taskId });
        },
      },
      agentService: {
        listSessions: async (query: any) => {
          note("sessions", {
            workspace: shown(query),
            ids: query.sessionIds,
            policy: query.runtimePolicy,
          });
          return (given.answers[count("sessions") - 1] ?? []).map((answered) => ({
            sessionId: answered.id,
            ...(answered.kind === null ? {} : { sessionKind: answered.kind }),
            workspace: original(answered.workspace),
          }));
        },
      },
      isCurrent: () => {
        const answer = !given.no.includes(count("current") + 1);
        note("current", { answer });
        return answer;
      },
      onRemoved: () => note("announce"),
    } as any);
  } catch (error) {
    end = (error as Error).message;
  }
  return { kind: "repair", name, given, calls, end };
};

const from = (first: number): number[] => Array.from({ length: 12 }, (_, at) => first + at);
const two = { index: ["a", "b"], answers: [[session("a"), session("b")]] };
const batches = {
  index: ids(65),
  answers: [[session("s1")], [session("s65")]],
};
const small: [string, Partial<Given>][] = [
  ["one-child", { index: ["a"], answers: [[session("a")]] }],
  ["agent-fails", { index: ["a"], fails: { call: "sessions", number: 1 } }],
];
const cases: [string, Partial<Given>][] = [
  ...small,
  ["empty-index", {}],
  ["all-visible", { index: ["a", "b"], visible: ["a", "b"] }],
  [
    "visible-left-out",
    { index: ["a", "b"], visible: ["a"], answers: [[session("a"), session("b")]] },
  ],
  ["not-answered", { index: ["a", "b"], answers: [[session("b")]] }],
  ["64-ids", { index: ids(64), answers: [[session("s64")]] }],
  ["65-ids", batches],
  ["129-ids", { index: ids(129), answers: [[], [session("s128")], [session("s129")]] }],
  ...[
    "interactive",
    "fork",
    "selection_side_chat",
    "workflow_parent",
    "workflow_child",
    "subagent_child",
    "nested_workflow_child",
    null,
  ].map((kind): [string, Partial<Given>] => [
    `kind-${kind ?? "absent"}`,
    { index: ["a"], answers: [[session("a", kind)]] },
  ]),
  ["not-asked-for", { index: ["a"], answers: [[session("z"), session("a")]] }],
  [
    "of-another-batch",
    { index: ids(65), answers: [[session("s65")], [session("s1"), session("s65")]] },
  ],
  ["answered-twice", { index: ["a"], answers: [[session("a"), session("a")]] }],
  ["indexed-twice", { index: ["a", "a"], answers: [[session("a")]] }],
  ...(
    [
      ["same-identity", HOST, HOST],
      ["same-identity-other-path", HOST, { path: "/work/two", identity: "host-1" }],
      ["identity-with-blanks", HOST, { path: "/work/one", identity: " host-1\ufeff" }],
      ["other-identity", HOST, { path: "/work/one", identity: "host-2" }],
      ["identity-missing-in-the-answer", HOST, ONE],
      ["identity-missing-in-the-target", ONE, HOST],
      ["blank-identity-is-the-path", ONE, { path: "/work/one", identity: "  " }],
      ["other-path", ONE, { path: "/work/two", identity: null }],
      ["path-with-a-slash-behind", ONE, { path: "/work/one/", identity: null }],
      ["identity-that-is-the-path", ONE, { path: "/work/two", identity: "/work/one" }],
    ] as [string, Workspace, Workspace][]
  ).map(([name, target, workspace]): [string, Partial<Given>] => [
    name,
    { target, index: ["a"], answers: [[session("a", CHILD, workspace)]] },
  ]),
  ...[1, 2, 3, 4, 5].map((first): [string, Partial<Given>] => [
    `turns-at-${first}`,
    { ...two, no: from(first) },
  ]),
  ["turns-before-the-second-batch", { ...batches, no: from(4) }],
  ["no-at-the-announcement-alone", { ...two, no: [3] }],
  ["list-fails", { index: ["a"], fails: { call: "list", number: 1 } }],
  ["agent-fails-in-the-second-batch", { ...batches, fails: { call: "sessions", number: 2 } }],
  ["removal-fails", { ...two, fails: { call: "remove", number: 1 } }],
  ["second-removal-fails", { ...two, fails: { call: "remove", number: 2 } }],
  ["announcement-fails", { ...two, fails: { call: "announce", number: 1 } }],
];

const mode = process.argv[2];
const rows: object[] = [];
for (const [name, given] of mode === "record" ? cases : small) rows.push(await play(name, given));
if (mode === "record") {
  if (existsSync(RECORD)) throw new Error("the record stands already and is not written again");
  const meta = {
    kind: "meta",
    original: "packages/services/src/task-facts/repairSubagentTaskIndex.ts",
    engine: `bun ${process.versions.bun}`,
    doubles: "the index of tasks and the agent, in memory; nothing real was read or removed",
    cases: rows.length,
  };
  const text = [meta, ...rows].map((row) => `${JSON.stringify(row)}\n`).join("");
  writeFileSync(
    RECORD,
    text.replace(
      /[^\n -~]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );
  console.log(`${rows.length + 1} rows written`);
} else {
  console.log(JSON.stringify(rows));
}
