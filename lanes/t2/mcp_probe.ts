// Lane t2, twelfth brief, part 2: what the original's MCP client does, pinned for the design.
// Runs ONLY against the stand-in server lanes/t2/scratch/mcp-stand-in/server.ts, with HOME, the
// workspace, the database and every config file under lanes/t2/scratch (refuses otherwise).
// Phases: C = config files and precedence (createConfig); P = pure pieces (tool entry, names,
// schemas, result formatting, permission per mode, "always allow" rules); A = the real bootstrap
// app (createZCodeApp through the registry backed test helper, scripted model, file database):
// startup, handshake, the request's tools, calls, errors, timeout, crash and reconnect, Escape,
// the rows saved, `/mcp`, close. Printout (masked) in lanes/t2/scratch/mcp-out/<stamp>.txt;
// the server's own log beside it.
// Run: HOME=$PWD/lanes/t2/scratch/mcp-home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t2/mcp_probe.ts
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const home = process.env.HOME ?? "";
if (home !== `${scratch}mcp-home` || homedir() !== home) {
  console.log(`REFUSED: HOME must be ${scratch}mcp-home`);
  process.exit(2);
}
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { createConfig } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/config/config-factory.ts`);
const mcpCore = await import(`${R}/core/src/mcp/index.ts`);
const { PermissionService } = await import(`${R}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${R}/core/src/tool/executor/permission-capability.ts`);
const { buildDefaultPermissionUpdates } = await import(`${R}/core/src/tool/executor/permission-suggestions.ts`);
const approval = await import(`${R}/tui/src/app-approval.ts`);
const { handleMcpCommand } = await import(`${R}/cli/src/command-center/handlers/mcp.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}mcp/${stamp}`;
const server = `${scratch}mcp-stand-in/server.ts`;
const outDir = `${scratch}mcp-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
const serverLog = `${outDir}/${stamp}.server.log`;
const bun = process.execPath;

// ---------- masking and printout ----------
const ids = new Map<string, string>();
const named = (prefix: string, m: string) => {
  if (!ids.has(m)) ids.set(m, `<${prefix}${[...ids.values()].filter((v) => v.startsWith(`<${prefix}`)).length + 1}>`);
  return ids.get(m)!;
};
const mask = (s: string): string => {
  s = s.split(root).join("<ROOT>").split(home).join("<HOME>").split(server).join("<SERVER>").split(bun).join("<BUN>");
  s = s.split(scratch).join("<SCRATCH>/");
  s = s.replace(/sess_[A-Za-z0-9_-]{8,}/g, (m) => named("S", m));
  s = s.replace(/\b(msg|part)_[0-9a-z]{8}_[0-9a-f-]{36}\b/g, (m) => named(m.slice(0, 1).toUpperCase() + "m", m));
  s = s.replace(/\b(msg|part|turn|trace|span|query|input|call|toolu|tool)_[0-9A-Za-z_-]{6,}/g, (m) => named(m.split("_")[0]!.slice(0, 2), m));
  s = s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
  s = s.replace(/\b[0-9a-f]{32}\b/g, "<hex32>").replace(/\b[0-9a-f]{16}\b/g, "<hex16>");
  return s.replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<iso>").replace(/\b1[6-9]\d{11}\b/g, "<ts>");
};
console.log(`printout\t${outFile}`);
let lines = 0;
const out = (label: string, value: unknown, max = 900) => {
  const s = mask(JSON.stringify(value) ?? "undefined");
  lines += 1;
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};
const serverLines = () => (existsSync(serverLog) ? readFileSync(serverLog, "utf8").split("\n").filter(Boolean) : []);
let serverMark = 0;
const flushServer = (label: string) => {
  const all = serverLines();
  for (const line of all.slice(serverMark)) {
    const [name, pid, kind, rest] = line.split("\t");
    lines += 1;
    const text = mask(`${name} ${named("P", `pid${pid}`)} ${kind} ${rest ?? ""}`);
    appendFileSync(outFile, `${label}.srv\t${text.length > 1200 ? `${text.slice(0, 1200)}...(${text.length})` : text}\n`);
  }
  serverMark = all.length;
};
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const json = (path: string, value: unknown) => {
  mkdirSync(path.slice(0, path.lastIndexOf("/")), { recursive: true });
  writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
};

// ---------- C: config files and precedence ----------
{
  const repo = `${root}/c-repo`;
  mkdirSync(`${repo}/.git`, { recursive: true });
  mkdirSync(`${repo}/sub/deeper`, { recursive: true });
  json(`${home}/.zcodium/cli/config.json`, {
    mcp: {
      servers: {
        shared: { type: "stdio", command: "user-shared" },
        "user-only": { command: "uo", environment: { A: "1" }, enable: false, timeout: 5 },
        remote: { type: "remote", url: "http://127.0.0.1:9/mcp", http_headers: { X: "1" } },
        bad: { type: "stdio" },
        sse1: { type: "sse", url: "http://127.0.0.1:9/sse", headers: { A: "b" }, oauth: { type: "authorization_code" } },
        both: { type: "stdio", command: "user-both", enabled: true, enable: false },
      },
    },
  });
  json(`${repo}/zcode.json`, { mcp: { servers: { shared: { command: "root-shared" }, "proj-root": { command: "pr", cwd: "tools" } } } });
  json(`${repo}/sub/.zcode/config.json`, { mcp: { servers: { shared: { command: "sub-shared" }, "proj-sub": { command: "ps" }, "proj-root": { command: "pr2" } } } });
  json(`${repo}/sub/zcode.json`, { mcp: { servers: { "proj-sub-json": { command: "psj", cwd: "/abs/elsewhere" } } } });
  for (const [label, cwd] of [["sub", `${repo}/sub`], ["deeper", `${repo}/sub/deeper`], ["repo", repo]] as const) {
    const result = createConfig({ workingDirectory: cwd, env: {} });
    out(`C.${label}.servers`, result.config.mcp.servers, 3000);
    out(`C.${label}.sources`, result.sources.mcp?.serverSources ?? result.sources, 1500);
    out(`C.${label}.features.mcp`, result.config.features?.mcp);
    out(`C.${label}.userDiagnostics`, result.sources.user?.diagnostics, 1500);
    out(`C.${label}.projectFiles`, (result.sources.project as Record<string, unknown> | undefined)?.paths ?? result.sources.project, 1500);
  }
  const envResult = createConfig({ workingDirectory: `${repo}/sub`, env: { ZCODE_MCP: "0", ZCODE_FEATURES_MCP: "false" } });
  out("C.env.features.mcp", envResult.config.features?.mcp);
  const skip = createConfig({ workingDirectory: `${repo}/sub`, env: {}, skipUserConfig: true });
  out("C.skipUser.servers", Object.keys(skip.config.mcp.servers));
}

// ---------- P: pure pieces ----------
const descriptor = (serverName: string, toolName: string, extra: Record<string, unknown> = {}) => ({
  serverName,
  toolName,
  name: `mcp__${mcpCore.toModelVisibleMcpNamePart?.(serverName) ?? serverName}__${toolName}`,
  description: `Tool ${toolName}.`,
  inputSchema: { type: "object", properties: { text: { type: "string" } } },
  ...extra,
});
{
  for (const name of ["stand-in", "probe.two", "a b/c", "___", "", "x..y", `Uni${String.fromCodePoint(0xe9)}`]) {
    out(`P.name ${JSON.stringify(name)}`, mcpCore.toMcpToolName({ serverName: name, toolName: "t.o.o-l" }));
  }
  const fake = { callTool: async () => ({ content: [] }) };
  const cases: Array<[string, Record<string, unknown>]> = [
    ["plain", {}],
    ["readOnly", { annotations: { readOnlyHint: true } }],
    ["destructive", { annotations: { destructiveHint: true, readOnlyHint: true } }],
    ["idempotent", { annotations: { idempotentHint: true } }],
    ["timeout", { timeoutMs: 1234 }],
    ["noSchema", { inputSchema: undefined }],
    ["badProps", { inputSchema: { type: "string", properties: [1] } }],
    ["alwaysLoad", { alwaysLoad: true, searchHint: "find things" }],
  ];
  for (const [label, extra] of cases) {
    const d = descriptor("stand-in", "echo", extra);
    const entry = mcpCore.createMcpToolEntry(mcpCore.toMcpToolName(d), d, fake, false);
    const { handler: _h, formatModelContent: _f, ...rest } = entry;
    out(`P.entry.${label}`, rest, 3000);
  }
  const results: Array<[string, unknown]> = [
    ["text", { content: [{ type: "text", text: "a" }, { type: "text", text: "" }, { type: "text", text: "b" }] }],
    ["empty", { content: [] }],
    ["error", { content: [{ type: "text", text: "boom" }], isError: true }],
    ["errorMessageOnly", { content: [{ type: "text", text: "boom" }], isError: true, _meta: { "zcode/errorPresentation": "message-only" } }],
    ["image", { content: [{ type: "text", text: "t" }, { type: "image", data: "AAAA", mimeType: "image/png" }] }],
    ["imageNoMime", { content: [{ type: "image", data: "AAAA" }] }],
    ["audio", { content: [{ type: "audio", data: "AAAA", mimeType: "audio/wav" }] }],
    ["resource", { content: [{ type: "resource", resource: { uri: "file:///x", text: "r" } }] }],
    ["resourceLink", { content: [{ type: "resource_link", uri: "file:///y", name: "y" }] }],
    ["structured", { content: [{ type: "text", text: "a" }], structuredContent: { k: [1, 2] } }],
    ["structuredEmpty", { content: [], structuredContent: {} }],
    ["notMcp", { other: 1 }],
    ["string", "plain"],
  ];
  for (const [label, value] of results) out(`P.format.${label}`, mcpCore.formatMcpToolResult(value), 1500);

  const service = new PermissionService();
  const context = { workingDirectory: "/w", workspaceRoot: "/w" };
  const permissionCases: Array<[string, Record<string, unknown>]> = [
    ["plain", {}],
    ["readOnly", { annotations: { readOnlyHint: true } }],
    ["destructive", { annotations: { destructiveHint: true } }],
  ];
  for (const [label, extra] of permissionCases) {
    const d = descriptor("stand-in", "echo", extra);
    const name = mcpCore.toMcpToolName(d);
    const entry = mcpCore.createMcpToolEntry(name, d, fake, false);
    const input = { text: "hi" };
    const capability = resolveRuntimePermissionCapability(entry, input, context);
    out(`P.capability.${label}`, capability, 1500);
    for (const mode of ["plan", "build", "edit", "guarded", "yolo"]) {
      const decision = service.checkPermission(
        { toolName: name, input, riskLevel: entry.metadata.riskLevel, mode, workingDirectory: "/w" },
        capability,
        null,
      );
      out(`P.decision.${label}.${mode}`, decision, 1200);
    }
    const updates = buildDefaultPermissionUpdates(name, input, entry.permissionCapabilityGroup);
    out(`P.suggested.${label}`, updates, 1200);
    const req = {
      requestId: "req_1", sessionId: "s", toolCallId: "call_1", toolName: name, traceId: "t", turnId: "u", input,
      reason: entry.permission.reason, riskLevel: entry.metadata.riskLevel, sideEffectScope: entry.metadata.sideEffectScope,
      suggestedPermissionUpdates: updates,
    };
    out(`P.panel.${label}.decisions`, approval.decisionsForApproval(req));
    out(`P.panel.${label}.labels`, approval.decisionsForApproval(req).map((d: string) => approval.approvalDecisionLabel(d, req)));
    out(`P.panel.${label}.description`, approval.approvalRequestDescription(req));
    out(`P.panel.${label}.scopes`, approval.approvalPermissionScopes(req));
    const { resolvedAt: _r, ...project } = approval.createApprovalResult(req, "allow_project");
    out(`P.panel.${label}.allow_project`, project, 1500);
    for (const rule of [{ toolName: name }, { toolName: "mcp__stand-in" }, { toolName: "mcp__stand-in__*" }, { toolName: "mcp" }]) {
      const decision = service.checkPermission(
        { toolName: name, input, riskLevel: entry.metadata.riskLevel, mode: "build", workingDirectory: "/w" },
        capability,
        { version: 1, allow: [rule] },
      );
      out(`P.rule.${label}.${rule.toolName}`, [decision.decision, decision.ruleId, decision.reason]);
    }
  }
}

// ---------- A: the bootstrap app against the stand-in ----------
const repo = `${root}/a-repo`;
const work = `${repo}/sub`;
mkdirSync(`${repo}/.git`, { recursive: true });
mkdirSync(work, { recursive: true });
json(`${home}/.zcodium/cli/config.json`, {
  mcp: {
    servers: {
      "stand-in": {
        type: "stdio",
        command: bun,
        args: [server, "--name", "stand-in", "--log", serverLog, "--set", "full"],
        env: { MCP_PROBE_FLAG: "from-config" },
        timeoutMs: 3000,
      },
      "bad.tools": {
        type: "stdio",
        command: bun,
        args: [server, "--name", "bad.tools", "--log", serverLog, "--set", "bad"],
      },
      "gone": { type: "stdio", command: `${root}/no-such-program` },
      "slowstart": {
        type: "stdio",
        command: bun,
        args: [server, "--name", "slowstart", "--log", serverLog, "--set", "small", "--delay", "3000"],
        timeoutMs: 1200,
      },
      "off": { type: "stdio", command: bun, args: [server, "--name", "off", "--log", serverLog], enabled: false },
    },
  },
});
json(`${work}/.zcode/config.json`, {
  mcp: {
    servers: {
      "probe.two": {
        command: bun,
        args: [server, "--name", "probe.two", "--log", serverLog, "--set", "small"],
        cwd: ".",
        timeoutMs: 2000,
      },
    },
  },
});
const dbPath = `${root}/db/db.sqlite`;
mkdirSync(`${root}/db`, { recursive: true });
const store = await storage.SqliteSessionStore.openStartup({ dbPath });
const db = new Database(dbPath, { readonly: true });
const quiet = (): unknown =>
  new Proxy({}, {
    get(_t, prop) {
      if (prop === "then" || typeof prop === "symbol") return undefined;
      if (prop === "child" || prop === "createLogger") return () => quiet();
      return () => undefined;
    },
  });

type Msg = { role: string; content: unknown; toolCalls?: Array<{ name: string }> };
const small = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const calling = (...list: Array<[string, string, unknown]>) => ({ finishReason: "tool-calls", text: "", toolCalls: list.map(([id, name, input]) => ({ id, name, input })), usage: small });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage: small });
let script: Array<(r: Record<string, unknown>) => unknown> = [];
let requestCount = 0;
const showTools = (label: string, request: Record<string, unknown>) => {
  const tools = (request.tools ?? []) as Array<Record<string, unknown>>;
  out(`${label}.toolNames`, tools.map((t) => t.name), 3000);
  out(`${label}.toolSearchEnabled`, request.toolSearchEnabled);
  for (const tool of tools.filter((t) => String(t.name).startsWith("mcp__"))) out(`${label}.tool`, tool, 2500);
  const messages = request.messages as Msg[];
  const system = messages.filter((m) => m.role === "system").map((m) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content))).join("\n");
  const hits = system.split("\n").filter((line) => /mcp|stand-in|Stand-in server/i.test(line));
  out(`${label}.systemMcpLines`, hits.length);
  for (const hit of hits.slice(0, 12)) out(`${label}.systemMcp`, hit, 400);
};
const showResults = (label: string, request: Record<string, unknown>) => {
  const messages = request.messages as Msg[];
  let start = messages.length;
  while (start > 0 && messages[start - 1]!.role === "tool") start -= 1;
  for (const m of messages.slice(start)) {
    const text = typeof m.content === "string" ? m.content : "";
    if (text.length > 2000) {
      out(`${label}.toolMsg.long`, { length: text.length, head: text.slice(0, 40), tail: text.slice(-300) }, 1000);
    } else {
      out(`${label}.toolMsg`, m.content, 1500);
    }
  }
};
const generate = async (request: Record<string, unknown>) => {
  const messages = request.messages as Msg[];
  const sys = messages.filter((m) => m.role === "system").map((m) => String(m.content)).join("\n");
  if (sys.includes("Generate a concise title")) return answer("Probe title");
  requestCount += 1;
  const step = script.shift();
  return step ? await step(request) : answer("(script empty)");
};
const asked: unknown[] = [];
const permissionBroker = {
  requestPermission: async (request: unknown) => {
    asked.push(request);
    return { decision: "allow", resolvedAt: new Date() };
  },
};
const makeApp = async (name: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: false,
    env: { HOME: home, PATH: process.env.PATH ?? "", MCP_PARENT_ONLY: "1" },
    permissionBroker,
    loggerFactory: quiet(),
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: work, titleGeneration: {} },
    sessionId: createSessionId(name),
  })) as Record<string, (...args: never[]) => Promise<unknown>> & { sessionId: string };
const brief = (value: unknown) => {
  const v = value as Record<string, unknown> | undefined;
  return { kind: v?.kind, response: v?.response, error: v?.error, status: v?.status };
};
const timed = async <T>(label: string, work: () => Promise<T>) => {
  const started = Date.now();
  try {
    const value = await work();
    out(`${label}.ms`, Date.now() - started);
    return value;
  } catch (error) {
    out(`${label}.threw`, { ms: Date.now() - started, error: String(error).slice(0, 400) });
    return undefined;
  }
};

const A = await timed("A.create", () => makeApp("mcp-probe"));
if (!A) throw new Error("the app was not created");
await sleep(300);
flushServer("A.create");
out("A.status.beforeTurn", await A.listMcpServers(), 1500);

script = [
  async (r) => {
    showTools("T1.req1", r);
    return calling(
      ["call_echo", "mcp__stand-in__echo", { text: "hello" }],
      ["call_image", "mcp__stand-in__make_image", {}],
      ["call_fail", "mcp__stand-in__fail", {}],
      ["call_struct", "mcp__stand-in__struct", {}],
      ["call_big", "mcp__stand-in__big", {}],
      ["call_two", "mcp__probe_two__echo", { text: "two" }],
      ["call_unknown", "mcp__stand-in__nothere", { text: "x" }],
    );
  },
  async (r) => {
    showResults("T1.req2", r);
    return answer("done one");
  },
];
out("T1.result", brief(await timed("T1", () => A.submitPrompt("probe one" as never))));
flushServer("T1");
out("T1.asked.count", asked.length);
for (const request of asked.splice(0, 2)) out("T1.asked", request, 2500);
asked.splice(0);
out("T1.status", await A.listMcpServers(), 1500);

const sessionId = A.sessionId;
const rowsOf = (sql: string, ...args: unknown[]) => {
  try {
    return db.query(sql).all(...(args as never[])) as Array<Record<string, unknown>>;
  } catch (error) {
    out("rows.error", String(error).slice(0, 300));
    return [];
  }
};
out("T1.rows.partColumns", rowsOf("select name from pragma_table_info('part')").map((r) => r.name));
const parts = rowsOf("select p.data as data from part p join message m on m.id = p.message_id where m.session_id = ? and json_extract(p.data, '$.tool') like 'mcp__%' order by p.rowid", sessionId) as Array<{ data: string }>;
out("T1.rows.parts", parts.length);
for (const p of parts.slice(0, 3)) out("T1.rows.part", JSON.parse(p.data), 2500);
const tables = (db.query("select name from sqlite_master where type='table' order by name").all() as { name: string }[]).map((r) => r.name);
for (const t of tables.filter((x) => /usage/i.test(x))) {
  const rows = rowsOf(`select * from "${t}" where rowid in (select rowid from "${t}" order by rowid desc limit 3)`);
  for (const row of rows) out(`T1.rows.${t}`, row, 1500);
}

script = [
  async () => calling(["call_slow2", "mcp__probe_two__slow", { ms: 4000 }]),
  async (r) => {
    showResults("T2.req2", r);
    return answer("done two");
  },
];
out("T2.result", brief(await timed("T2", () => A.submitPrompt("probe timeout" as never))));
await sleep(2500);
flushServer("T2");
out("T2.status", await A.listMcpServers(), 1500);

script = [
  async () => calling(["call_crash", "mcp__stand-in__crash", {}]),
  async (r) => {
    showResults("T3.req2", r);
    return calling(["call_after", "mcp__stand-in__echo", { text: "after crash" }]);
  },
  async (r) => {
    showResults("T3.req3", r);
    return answer("done three");
  },
];
out("T3.result", brief(await timed("T3", () => A.submitPrompt("probe crash" as never))));
flushServer("T3");
out("T3.status", await A.listMcpServers(), 1500);

const controller = new AbortController();
script = [
  async () => {
    setTimeout(() => controller.abort(), 700);
    return calling(["call_abort", "mcp__stand-in__slow", { ms: 2500 }]);
  },
  async (r) => {
    showResults("T4.req2", r);
    return answer("done four");
  },
];
out("T4.result", brief(await timed("T4", () => A.submitPrompt("probe abort" as never, { abortSignal: controller.signal } as never))), 1500);
await sleep(2500);
flushServer("T4");
out("T4.status", await A.listMcpServers(), 1500);
script = [
  async (r) => {
    showResults("T4b.req1", r);
    return answer("after abort");
  },
];
out("T4b.result", brief(await timed("T4b", () => A.submitPrompt("after abort" as never))));
const abortParts = rowsOf("select p.data as data from part p join message m on m.id = p.message_id where m.session_id = ? and json_extract(p.data, '$.tool') like 'mcp__%' order by p.rowid desc limit 1", sessionId) as Array<{ data: string }>;
for (const p of abortParts) out("T4.rows.part", JSON.parse(p.data), 2000);

// `/mcp` (the TUI's command center handler on this app).
const deps = { getApp: async () => A } as never;
for (const args of ["", "list", "status", "disconnect probe.two", "status", "connect probe.two", "connect nope", "disconnect nope", "bogus", "connect"]) {
  const result = (await timed(`M ${args}`, () => handleMcpCommand(args, deps))) as Record<string, unknown> | undefined;
  out(`M.${args || "(none)"}`, result?.response, 1200);
}
await sleep(500);
flushServer("M");

if (typeof (A as Record<string, unknown>).setMode === "function") {
  for (const mode of ["edit", "guarded", "yolo", "build"]) {
    const changed = await timed(`MODE.${mode}.set`, () => (A as Record<string, (m: string) => Promise<unknown>>).setMode(mode));
    out(`MODE.${mode}.setResult`, changed, 400);
    script = [
      async () => calling([`call_mode_${mode}`, "mcp__stand-in__echo", { text: mode }]),
      async (r) => {
        showResults(`MODE.${mode}`, r);
        return answer(`mode ${mode}`);
      },
    ];
    out(`MODE.${mode}.result`, brief(await timed(`MODE.${mode}`, () => A.submitPrompt(`mode ${mode}` as never))));
    out(`MODE.${mode}.asked`, asked.length);
    for (const request of asked.splice(0)) out(`MODE.${mode}.request`, request, 1500);
  }
} else {
  out("MODE", "the app has no setMode");
}

const pidsBeforeClose = [...new Set(serverLines().map((line) => Number(line.split("\t")[1])))];
const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
out("A.alive.beforeClose", { pids: pidsBeforeClose.length, alive: pidsBeforeClose.filter(alive).length });
await timed("A.close", () => (A as Record<string, () => Promise<unknown>>).close());
await sleep(1500);
flushServer("A.close");
out("A.alive.afterClose", { pids: pidsBeforeClose.length, alive: pidsBeforeClose.filter(alive).length });
out("requests", requestCount);
console.log(`lines\t${lines}\tserverLines\t${serverLines().length}`);
process.exit(0);
