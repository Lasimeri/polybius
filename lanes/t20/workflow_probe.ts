// What the original's workflow stores answer for a fixed scratch root.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/workflow_probe.ts
// Replayed by crates/zc-adapters/src/workflow/index.rs. Paths print with the root as <root>.
// Errors print their message only for the adapter's own messages (`error <message>`); a
// schema or JSON failure prints `error <name>` (the port's zod 3 and serde texts differ).
import { mkdirSync, writeFileSync, existsSync, renameSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import {
  createNodeWorkflowDefinitionStore,
  createNodeWorkflowStore,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/workflow/index.ts";

const base = join(process.cwd(), "lanes/t20/scratch");
const root = join(base, "workflow");
if (existsSync(root)) renameSync(root, join(base, `workflow-old-${Date.now()}`));
mkdirSync(root, { recursive: true });
const clean = (s: string) => s.split(root).join("<root>");
const OWN = ["Workflow artifact path", "Workflow definition id"];
async function row(name: string, f: () => Promise<unknown>) {
  try {
    const value = await f();
    console.log(`${name}\t${clean(JSON.stringify(value === undefined ? "undefined" : value))}`);
  } catch (error) {
    const e = error as Error;
    const own = OWN.some((p) => e.message.startsWith(p));
    console.log(`${name}\terror ${own ? e.message : e.name}`);
  }
}

const strategy = {
  clarify: { confidenceThreshold: 0.8, maxRounds: 3, minRounds: 1 },
  executor: { drainingChangeHours: 1, frontierTarget: 3, maxConcurrentLoops: 2, maxConsecutiveErrors: 3, maxPlannerRuns: 10 },
  finalCritic: { maxIterations: 3 },
  reactLoop: { maxRounds: 30 },
};
function snapshot(runId: string, cwd: string, updatedAt: string, status: string) {
  return {
    activities: [],
    artifacts: [],
    createdAt: "2026-05-06T00:00:00.000Z",
    cwd,
    graph: { edges: [], nodes: [{ dependsOn: [], id: "task:scan", kind: "task", status: "pending", title: "Scan" }] },
    kind: "audit",
    phaseOrder: ["exec"],
    phases: [{ phase: "exec", status: "pending" }],
    recoveryActions: [],
    runId,
    schemaVersion: 1,
    sessionLinks: [],
    status,
    strategy,
    task: `task ${runId}`,
    updatedAt,
  };
}

const store = createNodeWorkflowStore({ rootDir: join(root, "store") });
await row("list empty", () => store.listRuns());
await row("write a", () => store.writeSnapshot(snapshot("wf_a", "/repo", "2026-05-06T00:00:01.000Z", "running") as never));
await row("write b", () => store.writeSnapshot(snapshot("wf/b c", "/other", "2026-05-06T00:00:03.000Z", "completed") as never));
await row("write c", () => store.writeSnapshot(snapshot("wf_c", "/repo", "2026-05-06T00:00:02.000Z", "running") as never));
await row("rewrite a", () => store.writeSnapshot(snapshot("wf_a", "/repo", "2026-05-06T00:00:04.000Z", "completed") as never));
await row("write invalid", () => store.writeSnapshot({ runId: "x" } as never));
await row("list all", () => store.listRuns());
await row("list repo limit 1", () => store.listRuns({ cwd: "/repo", limit: 1 }));
await row("list kind other", () => store.listRuns({ kind: "other" }));
await row("list limit -1", () => store.listRuns({ limit: -1 }));
await row("latest other", async () => (await store.readLatestRun({ cwd: "/other" }))?.runId);
await row("latest none", () => store.readLatestRun({ cwd: "/none" }));
await row("read missing", () => store.readRun("nope"));
await row("read b status", async () => (await store.readRun("wf/b c"))?.status);
// Keys in the schema's (alphabetical) order: the original writes the object as given, the
// port writes the contract struct's order, so this order makes the written bytes comparable.
const event = { kind: "audit", message: "go", runId: "wf_a", timestamp: "2026-05-06T00:00:05.000Z", type: "run_started" };
await row("append event", () => store.appendEvent(event as never));
await row("append event 2", () => store.appendEvent({ ...event, type: "run_completed", message: undefined } as never));
await row("append bad event", () => store.appendEvent({ ...event, type: "nope" } as never));
await row("read events", async () => (await store.readEvents("wf_a")).map((e) => e.type));
await row("read no events", () => store.readEvents("wf_c"));
await row("artifact", () => store.writeArtifact("wf_a", "notes/./a//b.md", "A"));
await row("artifact dotdot", () => store.writeArtifact("wf_a", "x/../../y", "A"));
await row("artifact absolute", () => store.writeArtifact("wf_a", "/etc/x", "A"));
await row("artifact folded", () => store.writeArtifact("wf_a", "x/../y/", "A"));
await row("report", () => store.writeReport("wf_a", "# Report\n"));
await row("segment", () => store.writeArtifact("\u00e9".repeat(130), "r.md", "R"));
await row("segment empty", () => store.writeArtifact("", "r.md", "R"));
console.log(`index\t${JSON.stringify(readFileSync(join(root, "store/index.json"), "utf8"))}`);
console.log(`runs\t${JSON.stringify(readdirSync(join(root, "store/runs")).sort())}`);
console.log(`events file\t${JSON.stringify(readFileSync(join(root, "store/runs/wf_a/events.jsonl"), "utf8"))}`);

const defs = join(root, "defs");
const definition = (id: string) => ({
  definitionId: id,
  definitionVersion: "1",
  kind: "audit",
  phaseOrder: ["inspect", "complete"],
  phases: [
    { description: "Inspect.", phase: "inspect", title: "Inspect" },
    { behavior: "complete", description: "Report.", phase: "complete", title: "Complete" },
  ],
  strategy,
  title: `Workflow ${id}`,
});
const definitionStore = createNodeWorkflowDefinitionStore({ definitionsDir: defs });
await row("defs missing dir", () => definitionStore.listDefinitions());
mkdirSync(defs, { recursive: true });
writeFileSync(join(defs, "b-two.json"), JSON.stringify(definition("b-two")));
writeFileSync(join(defs, "a_one.json"), JSON.stringify(definition("a_one")));
writeFileSync(join(defs, "notes.txt"), "x");
writeFileSync(join(defs, ".json"), "{}");
await row("defs list", async () => (await definitionStore.listDefinitions()).map((d) => d.title));
writeFileSync(join(defs, "c.json"), JSON.stringify(definition("other")));
await row("defs mismatch", () => definitionStore.listDefinitions());
await row("def bad id", () => definitionStore.readDefinition("a/b"));
await row("def dot id", () => definitionStore.readDefinition(".."));
await row("def space id", () => definitionStore.readDefinition("a b"));
await row("def missing", () => definitionStore.readDefinition("zzz"));
writeFileSync(join(defs, "broken.json"), "{");
await row("def broken", () => definitionStore.readDefinition("broken"));
