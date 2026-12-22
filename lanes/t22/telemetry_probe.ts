// What the original's MCP telemetry tracker emits (ids, events, process listing).
// Run: ./x js lanes/t22/telemetry_probe.ts
import { createMcpTelemetryTracker, resolvePluginName } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/telemetry.ts";

const ascii = (s: string) => s.replace(/[^\x00-\x7f]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const log = console.log;
console.log = (line: string) => log(ascii(line));
let clock = 1000;
let ids = 0;
const events: unknown[] = [];
const t = createMcpTelemetryTracker({
  arch: "x64",
  platform: "linux",
  idSalt: "salt-1",
  now: () => clock,
  randomId: () => `inst-${++ids}`,
  onEvent: (e) => events.push(e),
  processProbe: { reset() {}, sampleProcessTrees: async () => new Map(), treeScope: "process_tree" } as never,
  logicalCpuCount: 4,
  totalMemoryGb: 16,
  timer: { setInterval: () => ({}), clearInterval() {} },
});
const names = ["custom-a", "plugin:acme:srv", "node_repl", "plugin:node_repl:x y", "plugin: :k", "plugin:"];
for (const [i, n] of names.entries()) t.registerConnection({ connectionId: `c${i}`, isolation: "workspace", serverName: n });
t.registerConnection({ connectionId: "b1", isolation: "session", serverName: "plugin:z/\u00e9:k", source: "builtin" });
for (const [i] of names.entries()) console.log(`started\tc${i}\t${JSON.stringify(t.recordProcessStarted({ connectionId: `c${i}`, pid: 100 + i }) ?? null)}`);
console.log(`started\tb1\t${JSON.stringify(t.recordProcessStarted({ connectionId: "b1", pid: 200 }) ?? null)}`);
console.log(`started\tbad pid\t${JSON.stringify(t.recordProcessStarted({ connectionId: "c0", pid: 0 }) ?? null)}`);
console.log(`started\tunknown\t${JSON.stringify(t.recordProcessStarted({ connectionId: "zz", pid: 5 }) ?? null)}`);
t.acquireOwner({ connectionId: "c0", ownerId: "o1", sessionId: "s1" });
t.acquireOwner({ connectionId: "c0", ownerId: "o2", sessionId: "s1" });
t.acquireOwner({ connectionId: "c0", ownerId: "o3" });
clock = 61_000;
t.recordProcessCrashed({ connectionId: "c0", exitCode: 1, signal: null });
t.recordProcessCrashed({ connectionId: "c0", exitCode: 1, signal: null });
t.recordSessionStartup({ configuredCount: 3, connectedCount: 2, failedCount: 1, processCount: 2, sessionId: "s1" });
t.recordProcessClosed({ connectionId: "c1" });
t.unregisterConnection({ connectionId: "c2" });
t.releaseOwner({ connectionId: "c0", ownerId: "o1" });
console.log(`list\tafter\t${JSON.stringify(t.listProcesses())}`);
console.log(`plugin\tnames\t${JSON.stringify(["plugin:a:b", "plugin: x :b", "plugin:", "x", "plugin:a"].map((n) => resolvePluginName(n) ?? null))}`);
for (const e of events) console.log(`event\t${JSON.stringify(e)}`);
