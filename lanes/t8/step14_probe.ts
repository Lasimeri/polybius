// Lane t8, fourth brief addendum: subagent/borrowed-mcp-port.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const B = await import(`${R}/core/src/subagent/borrowed-mcp-port.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const st = (status: string) => ({ status, transport: "stdio", toolCount: 1, updatedAt: "t" });
const parentSnapshot = {
  statuses: { a: st("connected"), b: st("failed"), cua: st("connected"), c: st("connected") },
  tools: [
    { serverName: "a", toolName: "one", inputSchema: {} },
    { serverName: "b", toolName: "two", inputSchema: {} },
    { serverName: "cua", toolName: "click", inputSchema: {} },
    { serverName: "c", toolName: "three", inputSchema: {} },
    { serverName: "z", toolName: "orphan", inputSchema: {} },
  ],
};
const calls: string[] = [];
const parent: any = { async callTool(request: any) { calls.push(request.serverName); return { content: [], isError: false }; },
  async close() { calls.push("close"); } };
const tryCall = async (port: any, server: string) => {
  try { await port.callTool({ serverName: server, toolName: "t" }, {}); return "ok"; } catch (e: any) { return e.message; }
};
const tryLife = async (fn: () => Promise<unknown>) => { try { await fn(); return "ok"; } catch (e: any) { return e.message; } };

for (const [label, scope, denied] of [["all", undefined, undefined], ["scoped", ["a", "b", "cua", "q"], new Set(["cua"])], ["empty", [], undefined]] as const) {
  const access = B.createBorrowedSubagentMcpAccess(parent, parentSnapshot as any, scope as any, denied as any);
  out(`${label}_statuses`, Object.keys(access.snapshot.statuses));
  out(`${label}_tools`, access.snapshot.tools.map((t: any) => `${t.serverName}/${t.toolName}`));
  out(`${label}_list`, (await access.port.listTools()).length);
  out(`${label}_status`, Object.keys(await access.port.status()));
  out(`${label}_calls`, [await tryCall(access.port, "a"), await tryCall(access.port, "b"), await tryCall(access.port, "cua"), await tryCall(access.port, "z")]);
}
const access = B.createBorrowedSubagentMcpAccess(parent, parentSnapshot as any);
out("life", [await tryLife(() => access.port.connectConfiguredServers({} as any)), await tryLife(() => access.port.connectServer("a", {} as any)),
  await tryLife(() => access.port.disconnectServer("a")), await tryLife(() => access.port.close())]);
out("parent_calls", calls);
