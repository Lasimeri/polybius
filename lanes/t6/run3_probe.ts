// Prints what the original answers for the cases pinned in the tests of lane t6's run 3
// (project-memory-recall's module-private pure functions: their text is cut from the original
// file, type-stripped by Bun's transpiler and run). Run from lanes/t6/scratch:
//   ../../../x js <absolute path of this file>
const H =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";
const source = await Bun.file(`${H}/project-memory-recall.ts`).text();
const tail = source.slice(source.indexOf("function hasRecalledEveryManifestEntry"));
const js = new Bun.Transpiler({ loader: "ts" }).transformSync(tail);
const { hasRecalledEveryManifestEntry, matchPrefetchedMemories, forwardTurnAbort } = new Function(
  `${js}; return { hasRecalledEveryManifestEntry, matchPrefetchedMemories, forwardTurnAbort };`,
)();

const out = (label: string, value: unknown) =>
  console.log(`${label} => ${value === undefined ? "undefined" : JSON.stringify(value)}`);

const entry = (filename: string) => ({ filename, filePath: `/memory/${filename}`, mtimeMs: 1 });
const memory = (filePath: string, content: string) => ({ content, filePath });
const prefetched = [
  { entry: entry("a.md"), memory: memory("/memory/a.md", "a1") },
  { entry: entry("b.md"), memory: memory("/memory/b.md", "b1") },
  { entry: entry("a.md"), memory: memory("/memory/a.md", "a2") },
];
const eligible = ["b.md", "a.md", "c.md", "a.md", "a.md"].map(entry);
out(
  "match",
  matchPrefetchedMemories(prefetched, eligible).map((m: { content: string }) => m.content),
);

const state: { manifest?: unknown[]; recalledPaths: Set<string> } = { recalledPaths: new Set() };
out("every no manifest", hasRecalledEveryManifestEntry(state));
state.manifest = [];
out("every empty", hasRecalledEveryManifestEntry(state));
state.manifest = [entry("a.md"), entry("b.md")];
state.recalledPaths.add("/memory/a.md");
out("every one of two", hasRecalledEveryManifestEntry(state));
state.recalledPaths.add("/memory/b.md");
out("every both", hasRecalledEveryManifestEntry(state));

{
  const turn = new AbortController();
  const controller = new AbortController();
  const detach = forwardTurnAbort(turn.signal, controller);
  turn.abort("user");
  out("forward live: aborted, reason", [controller.signal.aborted, controller.signal.reason]);
  detach();
}
{
  const turn = new AbortController();
  const controller = new AbortController();
  forwardTurnAbort(turn.signal, controller)();
  turn.abort("user");
  out("forward detached: aborted", controller.signal.aborted);
}
{
  const tools = await Bun.file(`${H}/runtime-tools.ts`).text();
  const fnText = tools.slice(tools.indexOf("function normalizeSubagentBackgroundBashMaxMs"));
  const constText = "const DEFAULT_SUBAGENT_BACKGROUND_BASH_MAX_MS = 3_600_000;";
  if (!tools.includes(constText)) throw new Error("constant changed");
  const normalize = new Function(
    `${constText}\n${new Bun.Transpiler({ loader: "ts" }).transformSync(fnText)}; return normalizeSubagentBackgroundBashMaxMs;`,
  )();
  out(
    "normalize undefined NaN -1 0 1.9 Infinity 2500.7",
    [undefined, NaN, -1, 0, 1.9, Infinity, 2500.7].map(normalize),
  );
}
{
  const broker = await import(`${H}/permission-broker.ts`);
  const requestOnly = { requestPermission: async () => ({}) };
  const full = { ...requestOnly, resolvePermission: () => true, listPendingRequests: () => [] };
  out("broker request-only resolvable, inspectable", [
    broker.isResolvablePermissionBroker(requestOnly),
    broker.isInspectablePermissionBroker(requestOnly),
  ]);
  out("broker full resolvable, inspectable", [
    broker.isResolvablePermissionBroker(full),
    broker.isInspectablePermissionBroker(full),
  ]);
}
{
  const turn = new AbortController();
  turn.abort("timeout");
  const controller = new AbortController();
  forwardTurnAbort(turn.signal, controller)();
  out("forward already aborted: aborted, reason", [
    controller.signal.aborted,
    controller.signal.reason,
  ]);
}
