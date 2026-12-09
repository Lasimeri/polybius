// Probe (lane t12, third run): one foreground run of createExploreSubagentPort(..).run with a
// stub runExploreAgent ("R"), as the Rust test drives it. Prints the parent event types in
// order, the output's fields, the files written under the output root (relative names), the
// output file's content and the metadata file's keys and status.
// Run from lanes/t12/scratch: HOME=$PWD ../../../x js <absolute path of this file>
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createExploreSubagentPort } = await import(`${C}/core/src/subagent/runner.ts`);
const fs = await import("node:fs");
const path = await import("node:path");
const root = new URL("./scratch/port_out_js", import.meta.url).pathname;

const parentEvents: string[] = [];
const port = createExploreSubagentPort({
  outputRootDir: root,
  createAgentId: () => "agent_p",
  emitParentEvent: async (event: any) => void parentEvents.push(event.type),
  runExploreAgent: async (request: any) => ({
    response: `R:${request.agentType}:${request.allowedTools.length > 0}`,
    traceId: "t",
    events: [],
  }),
  profiles: [],
});
const out = await port.run({
  sessionId: "sess_p",
  parentToolCallId: "call_p",
  agentType: "Explore",
  description: "D",
  prompt: "P",
  workingDirectory: "/w",
  workspaceRoot: "/w",
  trace: { traceId: "t" },
});
console.log("events", JSON.stringify(parentEvents));
console.log("output", JSON.stringify({ ...out, durationMs: typeof out.durationMs }));
const walk = (dir: string): string[] =>
  fs.readdirSync(dir, { withFileTypes: true }).flatMap((e: any) =>
    e.isDirectory() ? walk(path.join(dir, e.name)) : [path.relative(root, path.join(dir, e.name))],
  );
console.log("files", JSON.stringify(walk(root).sort()));
for (const f of walk(root)) {
  const text = fs.readFileSync(path.join(root, f), "utf8");
  if (f.endsWith(".json")) {
    const meta = JSON.parse(text);
    console.log("meta", f, JSON.stringify(Object.keys(meta)), meta.status);
  } else {
    console.log("text", f, JSON.stringify(text));
  }
}
