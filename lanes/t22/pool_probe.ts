// What the original's MCP connection pool does with a fake adapter of the probe.
// Run: ./x js lanes/t22/pool_probe.ts
import { createMcpConnectionPool } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/mcp/pool.ts";

const log: string[] = [];
let adapters = 0;
const pingAnswer = { value: true };
const statusOf = (s: string) => ({ status: s, transport: "stdio", toolCount: 1, updatedAt: "T" });
const pool = createMcpConnectionPool({
  idleGraceMs: 0,
  createAdapter: (input) => {
    const id = ++adapters;
    log.push(`create ${id} ${input.serverName} iso=${input.connectionContext.mcpIsolation} ws=${input.connectionContext.workspaceKey ?? "-"} sess=${input.connectionContext.sessionId ?? "-"} wd=${input.workingDirectory ?? "-"}`);
    let state = "connected";
    return {
      async connectServer(name: string) { log.push(`connect ${id} ${name}`); state = "connected"; return statusOf("connected"); },
      async connectConfiguredServers() { throw new Error("unused"); },
      async disconnectServer() { return undefined; },
      async status() { return { [input.serverName]: statusOf(state) }; },
      async listTools() { return [{ serverName: input.serverName, name: `t${id}` }]; },
      async callTool(r: { serverName: string }) { return { content: [{ type: "text", text: `call ${id} ${r.serverName}` }] }; },
      async pingServer() { log.push(`ping ${id}`); return pingAnswer.value; },
      toolListRevision() { return id * 10; },
      async close() { log.push(`close ${id}`); },
    } as never;
  },
});
const out = (n: string, v: unknown) => console.log(`pool\t${n}\t${JSON.stringify(v ?? null)}\t${JSON.stringify(log.splice(0))}`);
const cfg = { type: "stdio", command: "x", args: ["a"] };
const wcfg = { type: "stdio", command: "x", isolation: "workspace" };
const a = pool.acquireLease({ sessionId: " s1 ", leaseId: "A" });
const b = pool.acquireLease({ sessionId: "s2" });
out("a connect", await a.connectServer("one", cfg as never, { workingDirectory: "/w" }));
out("b connect same config", await b.connectServer("one", cfg as never, { workingDirectory: "/w" }));
out("stats 1", pool.stats());
out("a ws", await a.connectServer("ws", wcfg as never, { workspaceIdentity: " id1 ", workingDirectory: "/w" }));
out("b ws", await b.connectServer("ws", { isolation: "workspace", command: "x", type: "stdio" } as never, { workspaceIdentity: "id1" }));
out("stats 2", pool.stats());
out("a tools", await a.listTools());
out("a status", await a.status());
out("a revision", a.toolListRevision?.());
out("a call", await a.callTool({ serverName: "one", toolName: "t", arguments: {} } as never));
try { await a.callTool({ serverName: "zz", toolName: "t", arguments: {} } as never); } catch (e) { out("a call unleased", (e as Error).message); }
out("a ping", await a.pingServer!("one"));
out("a ping unleased", await a.pingServer!("zz"));
pingAnswer.value = false;
out("a revalidate dead", await a.connectServer("one", cfg as never, { workingDirectory: "/w", revalidate: true }));
pingAnswer.value = true;
out("a revalidate alive", await a.connectServer("one", cfg as never, { workingDirectory: "/w", revalidate: true }));
out("a config change", await a.connectServer("one", { ...cfg, args: ["b"] } as never, {}));
out("stats 3", pool.stats());
out("a disconnect", await a.disconnectServer("one"));
out("a disconnect again", await a.disconnectServer("one"));
out("a configured", await a.connectConfiguredServers({ ws: wcfg as never, two: { type: "stdio", command: "y", enabled: false } as never }, { workspaceIdentity: "id1" }));
out("stats 4", pool.stats());
await a.close();
out("a closed", pool.stats());
await b.close();
out("b closed", pool.stats());
await pool.close();
try { pool.acquireLease(); } catch (e) { out("closed pool", (e as Error).message); }
