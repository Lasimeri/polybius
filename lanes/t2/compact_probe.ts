// Lane t2, sixth brief: what the original's context compaction does, pinned on the real bootstrap
// app (createZCodeApp through the registry backed test helper), a scripted model and a REAL FILE
// DATABASE, in a scratch HOME and a scratch workspace. Part P runs the original's pure functions
// (policy, prompt, command parsers, error classifier); parts A to E run whole turns.
// Refuses to run unless HOME, os.homedir() and the workspace are under lanes/t2/scratch.
// Ids, the scratch paths and times are masked in the printout (lanes/t2/scratch/compact-out).
// Run: HOME=$PWD/lanes/t2/scratch/compact-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t2/compact_probe.ts
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const policy = await import(`${R}/core/src/compact/policy.ts`);
const manual = await import(`${R}/core/src/compact/manual.ts`);
const prompt = await import(`${R}/core/src/compact/prompt.ts`);
const micro = await import(`${R}/core/src/compact/microcompact.ts`);
const commands = await import(`${R}/core/src/runtime/helpers/commands.ts`);
const modelErrors = await import(`${R}/core/src/runtime/helpers/model-errors.ts`);
const tuiCompact = await import(`${R}/tui/src/app-compact-timeline.ts`);

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const home = process.env.HOME ?? "";
if (!home.startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be a scratch directory under lanes/t2/scratch");
}
const stamp = `${Date.now()}`;
const root = `${scratch}compact/${stamp}`;
const dir = `${root}/project`;
if (!dir.startsWith(scratch)) throw new Error("the workspace must be under lanes/t2/scratch");
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/a.txt`, "alpha line one\nalpha line two\n");
const dbPath = `${root}/db/db.sqlite`;
mkdirSync(`${root}/db`, { recursive: true });

// ---------- masking and printout ----------
const ids = new Map<string, string>();
const named = (prefix: string, m: string) => {
  if (!ids.has(m)) ids.set(m, `<${prefix}${[...ids.values()].filter((v) => v.startsWith(`<${prefix}`)).length + 1}>`);
  return ids.get(m)!;
};
const mask = (s: string): string => {
  s = s.split(root).join("<ROOT>").split(home).join("<HOME>");
  s = s.replace(/sess_[A-Za-z0-9_-]{8,}/g, (m) => named("S", m));
  s = s.replace(/checkpoint_[0-9a-f-]{36}/g, (m) => named("C", m));
  s = s.replace(/compact_[0-9a-f-]{36}/g, (m) => named("B", m));
  s = s.replace(/cmp_[0-9a-f-]{36}/g, (m) => named("O", m));
  s = s.replace(/\b(msg|part)_[0-9a-z]{8}_[0-9a-f-]{36}\b/g, (m) => named(m.slice(0, 1).toUpperCase() + "m", m));
  s = s.replace(/\b(msg|part|turn|trace|span|query|input|call)_[0-9A-Za-z_-]{6,}/g, (m) => named(m.split("_")[0]!.slice(0, 2), m));
  s = s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
  s = s.replace(/\b[0-9a-f]{32}\b/g, "<hex32>").replace(/\b[0-9a-f]{16}\b/g, "<hex16>");
  s = s.replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<iso>").replace(/\b1[6-9]\d{11}\b/g, "<ts>");
  return s.replace(/"gitUser":"[^"]*"/g, '"gitUser":"<user>"');
};
// ROWS_ONLY=1 (eleventh brief): only the rows phases below, every new row of every table
// printed whole (JSON columns parsed, nothing cut) to lanes/t2/scratch/compact-rows-out.
const rowsOnly = process.env.ROWS_ONLY === "1";
const outDir = `${scratch}${rowsOnly ? "compact-rows-out" : "compact-out"}`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
console.log(`printout\t${outFile}`);
const out = (label: string, value: unknown, max = 600) => {
  const s = mask(typeof value === "string" ? value : JSON.stringify(value) ?? "undefined");
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};

// ---------- P: the original's pure functions ----------
const cfgs: Array<[string, Record<string, unknown>]> = [
  ["w204800", { contextWindow: 204_800 }],
  ["w204800.out4096", { contextWindow: 204_800, maxOutputTokens: 4096 }],
  ["w204800.out32000", { contextWindow: 204_800, maxOutputTokens: 32_000 }],
  ["unknown", {}],
  ["w8192", { contextWindow: 8192 }],
  ["w1e6.out1e6", { contextWindow: 1_000_000, maxOutputTokens: 1_000_000 }],
];
for (const [name, c] of cfgs) {
  const t = policy.getAutoCompactThreshold(c);
  out(`P.threshold.${name}`, { effective: policy.getEffectiveContextWindowSize(c), reserve: policy.getAutoCompactOutputReserveTokens(c), threshold: t, microDefault: micro.buildDefaultMicrocompactThreshold(t) });
}
const two = [
  { role: "user", content: "x".repeat(30) },
  { role: "assistant", content: "y".repeat(31), toolCalls: [{ name: "Read", input: { file_path: "/a" } }] },
  { role: "tool", content: "z".repeat(3) },
];
out("P.estimate", { all: manual.estimateMessageTokens(two), one: manual.estimateMessageTokens([two[0]]), enough: manual.hasEnoughMessagesToCompact(two), enoughUserOnly: manual.hasEnoughMessagesToCompact([two[0]]) });
for (const [name, tokens, failures] of [["below", 170_799, 0], ["at", 170_800, 0], ["breaker", 999_999, 3]] as const) {
  const d = policy.shouldAutoCompact({ messages: two, config: { contextWindow: 204_800 }, consecutiveFailures: failures, tokenOverride: { source: "provider_usage", tokenCount: tokens } });
  out(`P.decide.${name}`, { should: d.shouldCompact, reason: d.reason, threshold: d.threshold });
}
const p0 = prompt.buildCompactPrompt(undefined);
const p1 = prompt.buildCompactPrompt("  focus on the files  ");
const nonAscii = (s: string) => [...s].filter((ch) => ch.charCodeAt(0) > 127).map((ch) => ch.codePointAt(0)!.toString(16));
const trailerLength = p0.length - p0.lastIndexOf("\n\nREMINDER:");
out("P.prompt", { length: p0.length, nonAscii: nonAscii(p0), head: p0.slice(0, 60), tail: p0.slice(-90), trailerLength, withInstr: p1.length - p0.length, instrBlock: p1.slice(p0.length - trailerLength, p1.length - trailerLength) });
const sample = "<analysis>\nthinking\n</analysis>\n\n<summary>\n1. Primary Request and Intent:\n   Read a.txt.\n\n\n2. More\n</summary>\n";
out("P.format", prompt.formatCompactSummary(sample));
const summaryMessage = prompt.buildCompactSummaryMessage(sample, { suppressFollowup: true });
out("P.summaryMessage", { length: summaryMessage.length, nonAscii: nonAscii(summaryMessage), text: summaryMessage }, 1200);
out("P.constants", { tooLong: manual.COMPACT_PROMPT_TOO_LONG_USER_MESSAGE, marker: manual.COMPACT_PROMPT_TOO_LONG_RETRY_MARKER, maxSummary: policy.MAX_OUTPUT_TOKENS_FOR_SUMMARY, cleared: micro.MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE, microTools: micro.DEFAULT_MICROCOMPACT_COMPACTABLE_TOOLS });
for (const input of ["/compact", "  /compact   focus on files  ", "/compact\tfoo", "/compactx", "/COMPACT", "/compress keep it short", "/compact    "]) {
  out(`P.parse.${JSON.stringify(input)}`, { core: commands.parseCompactCommand(input) ?? (commands.parseCompactCommand(input) === null ? "null" : "undefined"), tui: tuiCompact.compactCommandFromText(input) ?? "undefined" });
}
const llamaMessage = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
const llamaBody = JSON.stringify({ error: { code: 400, message: llamaMessage, type: "exceed_context_size_error" } });
const apiError = (message: string) => Object.assign(new Error(message), { name: "AI_APICallError", statusCode: 400, responseBody: llamaBody, isRetryable: false });
out("P.overflow", {
  llamaMessage: modelErrors.isModelContextExceededError(apiError(llamaMessage)),
  badRequestOnly: modelErrors.isModelContextExceededError(apiError("Bad Request")),
  wrapped: modelErrors.isModelContextExceededError({ message: "wrapper", cause: apiError(llamaMessage) }),
  finishLength: modelErrors.isContextExceededFinishReason("length", undefined),
  finishMarker: modelErrors.isContextExceededFinishReason("other", "model_context_window_exceeded"),
});

// ---------- the store, with a call log ----------
const real = await storage.SqliteSessionStore.openStartup({ dbPath });
let calls: string[] = [];
const store = new Proxy(real, {
  get(target, prop, receiver) {
    const v = Reflect.get(target, prop, receiver);
    if (typeof v !== "function" || typeof prop !== "string") return v;
    return (...args: unknown[]) => {
      let tag = prop;
      const a0 = args[0] as Record<string, unknown> | undefined;
      if (prop === "saveSessionEntry" && a0) tag += `(${a0.type})`;
      if (prop === "saveMessage" && a0) tag += `(${a0.role})`;
      if (prop === "savePart" && a0) tag += `(${a0.type})`;
      if (prop === "updateSession" && a0) tag += `(${Object.keys(a0).filter((k) => k !== "id").join(",")})`;
      calls.push(tag);
      return v.apply(target, args);
    };
  },
});
const db = new Database(dbPath, { readonly: true });
const tables = (db.query("select name from sqlite_master where type='table' order by name").all() as { name: string }[]).map((r) => r.name);
const counts = () => Object.fromEntries(tables.map((t) => [t, (db.query(`select count(*) as n from "${t}"`).get() as { n: number }).n]));
let last = counts();
const msgCount = (session: string) => (db.query("select count(*) as n from message where session_id = ?").get(session) as { n: number }).n;
const showRows = (label: string, session: string, since: number) => {
  const rows = (db.query("select id, data from message where session_id = ? order by sequence").all(session) as Array<{ id: string; data: string }>).slice(since);
  for (const row of rows) {
    const data = JSON.parse(row.data) as Record<string, unknown>;
    const parts = (db.query("select data from part where message_id = ? order by rowid").all(row.id) as Array<{ data: string }>).map((p) => {
      const part = JSON.parse(p.data) as Record<string, unknown>;
      const { id: _id, sessionID: _s, messageID: _m, ...rest } = part;
      return part.type === "text" ? { type: "text", synthetic: part.synthetic, text: String(part.text ?? "").slice(0, 160) } : rest;
    });
    const { id: _id, sessionID: _s, system: _sys, tools: _tools, ...info } = data;
    out(`${label}.row`, { info, parts }, 1500);
  }
};
const endPhase = (name: string) => {
  const now = counts();
  out(`${name}.calls`, calls.join(" "), 2000);
  out(`${name}.delta`, tables.filter((t) => now[t] !== last[t]).map((t) => `${t}${now[t]! - last[t]! >= 0 ? "+" : ""}${now[t]! - last[t]!}`).join(" "));
  calls = [];
  last = now;
};

// ---------- logger: compaction events only ----------
const logs: string[] = [];
const capture = (level: string, args: unknown[]) => {
  const context = (args[1] ?? {}) as Record<string, unknown>;
  const event = String(context.event ?? "");
  if (!/^compact\.|^model\.request\.token_limits/.test(event)) return;
  const keep = ["reason", "tokenCount", "tokenSource", "threshold", "contextWindow", "effectiveContextWindow", "outputReserveTokens", "maxOutputTokens", "phase", "compactReason", "trigger", "estimatedTokenCount", "providerBaseTokenCount", "providerIncrementalTokenCount", "failureCount", "errorMessage", "attempt", "inputBudgetTokens"];
  logs.push(`${level} ${event} ${JSON.stringify(Object.fromEntries(keep.filter((k) => context[k] !== undefined).map((k) => [k, context[k]])))}`);
};
const loggerOf = (): unknown =>
  new Proxy({}, {
    get(_t, prop) {
      if (prop === "then" || typeof prop === "symbol") return undefined;
      if (prop === "child") return () => loggerOf();
      return (...args: unknown[]) => capture(String(prop), args);
    },
  });
const loggerFactory = new Proxy({}, {
  get(_t, prop) {
    if (prop === "then" || typeof prop === "symbol") return undefined;
    if (prop === "createLogger") return () => loggerOf();
    return async () => undefined;
  },
});
const flushLogs = (label: string) => {
  for (const line of logs.splice(0)) out(`${label}.log`, line, 700);
};

// ---------- scripted model ----------
type Msg = { role: string; content: unknown; toolCalls?: Array<{ name: string }> };
const small = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const textOf = (m: Msg): string =>
  typeof m.content === "string"
    ? m.content
    : Array.isArray(m.content)
      ? (m.content as Array<Record<string, unknown>>).map((b) => (typeof b.text === "string" ? b.text : `[${String(b.type)}${b.toolName ? `:${String(b.toolName)}` : ""}]`)).join(" | ")
      : JSON.stringify(m.content);
const calling = (usage: Record<string, number>, ...list: Array<[string, string, unknown]>) => ({ finishReason: "tool-calls", text: "", toolCalls: list.map(([id, name, input]) => ({ id, name, input })), usage });
const answer = (value: string, usage: Record<string, number> = small) => ({ finishReason: "stop", text: value, usage });
const SUMMARY = "<analysis>\nthinking\n</analysis>\n\n<summary>\n1. Primary Request and Intent:\n   Read a.txt.\n</summary>";
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
let script: Array<(r: Record<string, unknown>) => unknown> = [];
let summaryScript: Array<(r: Record<string, unknown>) => unknown> = [];
let seq: string[] = [];
const isSummary = (messages: Msg[]) => {
  const lastUser = messages[messages.length - 1];
  return lastUser?.role === "user" && textOf(lastUser).startsWith("CRITICAL: Respond with TEXT ONLY");
};
const showRequest = (label: string, request: Record<string, unknown>) => {
  const messages = request.messages as Msg[];
  const tools = ((request.tools ?? []) as Array<{ name: string }>).map((t) => t.name);
  out(`${label}.req`, { count: messages.length, roles: messages.map((m) => m.role[0]).join(""), toolCount: tools.length, options: request.options, toolSearchEnabled: request.toolSearchEnabled }, 1200);
  messages.forEach((m, i) => {
    if (m.role === "system") return;
    const t = textOf(m);
    const calls = m.toolCalls?.map((c) => c.name).join(",");
    out(`${label}.m${i}`, `${m.role}${calls ? `[${calls}]` : ""}: ${t.length > 260 ? `${t.slice(0, 200)} ... ${t.slice(-50)} (${t.length})` : t}`, 400);
  });
};
let showNext: string | undefined;
const generate = async (request: Record<string, unknown>) => {
  const messages = request.messages as Msg[];
  const sys = messages.filter((m) => m.role === "system").map(textOf).join("\n");
  if (sys.includes("Generate a concise title")) return answer("Probe title");
  if (isSummary(messages)) {
    seq.push("summary");
    showRequest(`summary${seq.filter((s) => s === "summary").length}`, request);
    const step = summaryScript.shift();
    return step ? await step(request) : answer(SUMMARY);
  }
  seq.push("main");
  if (showNext) {
    showRequest(showNext, request);
    showNext = undefined;
  }
  const step = script.shift();
  return step ? await step(request) : answer("(script empty)");
};
const permissionBroker = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const makeApp = async (name: string, sessionId?: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    loggerFactory,
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir, titleGeneration: {} },
    sessionId: sessionId ?? createSessionId(name),
  })) as Record<string, (...args: never[]) => Promise<unknown>> & { sessionId: string };
type App = Awaited<ReturnType<typeof makeApp>>;
const send = async (a: App, input: string) => {
  const r = (await a.sendInput(input as never, {} as never)) as { kind?: string; completion?: Promise<unknown> };
  if (r?.kind === "started_turn" && r.completion) return { kind: r.kind, result: await r.completion };
  return r;
};
const brief = (value: unknown) => {
  const v = value as Record<string, unknown> | undefined;
  const result = (v?.result ?? v) as Record<string, unknown> | undefined;
  const projection = (result?.projection ?? {}) as Record<string, unknown>;
  return { kind: v?.kind, response: result?.response, contextUsed: projection.contextUsed, contextWindow: projection.contextWindow, usage: result?.usage };
};
const phase = async (name: string, body: () => Promise<void>) => {
  seq = [];
  try {
    await body();
  } catch (error) {
    const e = error as Record<string, unknown>;
    out(`${name}.thrown`, { message: e?.message, type: e?.type, retryable: e?.retryable, name: e?.name }, 900);
  }
  await sleep(250);
  out(`${name}.sequence`, seq.join(" "));
  flushLogs(name);
  endPhase(name);
};

// ---------- ROWS_ONLY: the complete rows of the compaction phases ----------
if (rowsOnly) {
  const maxRowid = (t: string) => (db.query(`select coalesce(max(rowid), 0) as n from "${t}"`).get() as { n: number }).n;
  const mark: Record<string, number> = {};
  const remember = () => {
    for (const t of tables) mark[t] = maxRowid(t);
  };
  const parsed = (row: Record<string, unknown>) =>
    Object.fromEntries(
      Object.entries(row).map(([k, v]) => {
        if (typeof v === "string" && (v.startsWith("{") || v.startsWith("["))) {
          try {
            return [k, JSON.parse(v)];
          } catch {
            return [k, v];
          }
        }
        return [k, v];
      }),
    );
  const dump = (label: string, sessionId: string) => {
    for (const t of tables) {
      const rows = db.query(`select * from "${t}" where rowid > ? order by rowid`).all(mark[t] ?? 0) as Record<string, unknown>[];
      rows.forEach((r, i) => out(`${label}.${t}.${i}`, parsed(r), 200000));
    }
    const session = db.query("select * from session where id = ?").get(sessionId) as Record<string, unknown> | null;
    out(`${label}.session`, session ? parsed(session) : null, 200000);
    remember();
  };
  remember();
  const A = await makeApp("rows-a");
  await phase("A1", async () => {
    script = [
      () => calling(small, ["call_read_a", "Read", { file_path: `${dir}/a.txt` }]),
      () => calling(small, ["call_write_w", "Write", { file_path: `${dir}/w.txt`, content: "w1\n" }]),
      () => answer("Turn one done."),
    ];
    await send(A, "Read a.txt and write w.txt please");
  });
  await phase("A2", async () => {
    script = [() => answer("Hi.")];
    await send(A, "Say hi");
  });
  remember();
  await phase("A3", async () => {
    summaryScript = [() => answer(SUMMARY, { inputTokens: 900, outputTokens: 40, totalTokens: 940 })];
    out("A3.result", brief(await A.submitPrompt("/compact   focus on the files  " as never)), 900);
  });
  dump("A3", A.sessionId);
  await phase("A4", async () => {
    script = [() => answer("Next.")];
    await send(A, "What next?");
  });
  dump("A4", A.sessionId);
  const B = await makeApp("rows-b");
  await phase("B1", async () => {
    script = [
      () => calling(small, ["call_read_b", "Read", { file_path: `${dir}/a.txt` }]),
      () => answer("Read done.", { inputTokens: 970_000, outputTokens: 7, totalTokens: 970_007 }),
    ];
    await send(B, "Read a.txt");
  });
  remember();
  await phase("B2", async () => {
    script = [() => answer("B2 done.")];
    await send(B, "Continue please");
  });
  dump("B2", B.sessionId);
  await phase("B3", async () => {
    script = [() => answer("Big again.", { inputTokens: 970_000, outputTokens: 7, totalTokens: 970_007 })];
    await send(B, "Again");
  });
  remember();
  await phase("B4", async () => {
    const fail = () => {
      throw new Error("summary endpoint down");
    };
    summaryScript = [fail, fail, fail, fail, fail, fail];
    script = [() => answer("B4 done anyway.")];
    await send(B, "Go on");
  });
  dump("B4", B.sessionId);
  const E = await makeApp("rows-e");
  await phase("E1", async () => {
    script = [() => answer("Hello.")];
    await send(E, "Hi");
  });
  remember();
  await phase("E2", async () => {
    script = [
      () => calling({ inputTokens: 970_000, outputTokens: 5, totalTokens: 970_005 }, ["call_read_e", "Read", { file_path: `${dir}/a.txt` }]),
      () => answer("E2 done."),
    ];
    await send(E, "Read a.txt and tell me");
  });
  dump("E2", E.sessionId);
  const C = await makeApp("rows-c");
  await phase("C1", async () => {
    script = [() => answer("One.")];
    await send(C, "First");
    script = [() => answer("Two.")];
    await send(C, "Second");
  });
  remember();
  await phase("C2", async () => {
    script = [
      () => {
        throw apiError(llamaMessage);
      },
      () => answer("Three."),
    ];
    await send(C, "Third");
  });
  dump("C2", C.sessionId);
  const D = await makeApp("rows-d");
  remember();
  await phase("D1", async () => {
    out("D1.result", brief(await D.submitPrompt("/compact" as never)), 900);
  });
  dump("D1", D.sessionId);
  await phase("D2", async () => {
    script = [() => answer("One.")];
    await send(D, "First");
    script = [() => answer("Two.")];
    await send(D, "Second");
  });
  remember();
  await phase("D3", async () => {
    const fail = () => {
      throw new Error("summary endpoint down");
    };
    summaryScript = [fail, fail];
    out("D3.result", brief(await D.submitPrompt("/compact" as never)), 900);
  });
  dump("D3", D.sessionId);
  await phase("D6", async () => {
    const controller = new AbortController();
    summaryScript = [
      (request) =>
        new Promise((_resolve, reject) => {
          const signal = request.abortSignal as AbortSignal | undefined;
          setTimeout(() => controller.abort(new Error("user escape")), 200);
          signal?.addEventListener("abort", () => reject(signal.reason ?? new Error("aborted")));
        }),
    ];
    out("D6.result", brief(await D.submitPrompt("/compact" as never, { abortSignal: controller.signal } as never)), 900);
  });
  dump("D6", D.sessionId);
  console.log(`done\tids=${ids.size}`);
  process.exit(0);
}

// ---------- A: manual /compact, then a turn, rewind, fork, reopen ----------
const A = await makeApp("compact-a");
endPhase("A0.createApp");
await phase("A1.turn.read+write", async () => {
  script = [
    () => calling(small, ["call_read_a", "Read", { file_path: `${dir}/a.txt` }]),
    () => calling(small, ["call_write_w", "Write", { file_path: `${dir}/w.txt`, content: "w1\n" }]),
    () => answer("Turn one done."),
  ];
  out("A1.result", brief(await send(A, "Read a.txt and write w.txt please")));
});
await phase("A2.turn.hi", async () => {
  script = [() => answer("Hi.")];
  out("A2.result", brief(await send(A, "Say hi")));
});
let before = msgCount(A.sessionId);
await phase("A3.compact.manual", async () => {
  summaryScript = [() => answer(SUMMARY, { inputTokens: 900, outputTokens: 40, totalTokens: 940 })];
  out("A3.result", brief(await A.submitPrompt("/compact   focus on the files  " as never)), 900);
});
showRows("A3", A.sessionId, before);
before = msgCount(A.sessionId);
await phase("A4.turn.after", async () => {
  showNext = "A4";
  script = [() => answer("Next.")];
  out("A4.result", brief(await send(A, "What next?")));
});
showRows("A4", A.sessionId, before);
await phase("A5.rewind.after.compact", async () => {
  const checkpoints = ((await A.listCheckpoints({ limit: 50 } as never)) ?? []) as Array<Record<string, unknown>>;
  out("A5.checkpoints", checkpoints.length);
  const target = checkpoints[checkpoints.length - 1];
  out("A5.rewind", await A.submitPrompt(`/rewind ${String(target?.checkpointId)}` as never), 1500);
  const fork = (await A.forkFromCheckpoint({ targetCheckpointId: target?.checkpointId } as never)) as Record<string, unknown>;
  out("A5.fork.keys", Object.keys(fork ?? {}).sort());
  const forkId = (db.query("select id from session where parent_id = ? order by rowid desc limit 1").get(A.sessionId) as { id: string } | null)?.id;
  if (forkId) {
    const rows = (db.query("select data from message where session_id = ? order by sequence").all(forkId) as Array<{ data: string }>).map((r) => JSON.parse(r.data) as Record<string, unknown>);
    out("A5.fork.messages", rows.map((r) => `${String(r.role)}:${String((r.semantics as Record<string, unknown> | undefined)?.kind ?? "")}`).join(" "), 900);
  }
});
await phase("A6.reopen", async () => {
  const again = await makeApp("compact-a-again", A.sessionId);
  const resumed = (await again.resume()) as Record<string, unknown>;
  out("A6.resume.keys", Object.keys(resumed ?? {}).sort());
  showNext = "A6";
  script = [() => answer("Reopened.")];
  out("A6.result", brief(await send(again, "After reopen")));
});

// ---------- B: automatic compaction before a turn's first request (provider usage) ----------
const B = await makeApp("compact-b");
endPhase("B0.createApp");
await phase("B1.turn.big.usage", async () => {
  script = [
    () => calling(small, ["call_read_b", "Read", { file_path: `${dir}/a.txt` }]),
    () => answer("Read done.", { inputTokens: 970_000, outputTokens: 7, totalTokens: 970_007 }),
  ];
  out("B1.result", brief(await send(B, "Read a.txt")));
});
before = msgCount(B.sessionId);
await phase("B2.turn.auto", async () => {
  showNext = "B2";
  script = [() => answer("B2 done.")];
  out("B2.result", brief(await send(B, "Continue please")));
});
showRows("B2", B.sessionId, before);
await phase("B3.turn.big.usage.again", async () => {
  script = [() => answer("Big again.", { inputTokens: 970_000, outputTokens: 7, totalTokens: 970_007 })];
  out("B3.result", brief(await send(B, "Again")));
});
before = msgCount(B.sessionId);
await phase("B4.turn.auto.fails", async () => {
  const fail = () => {
    throw new Error("summary endpoint down");
  };
  summaryScript = [fail, fail, fail, fail, fail, fail];
  showNext = "B4";
  script = [() => answer("B4 done anyway.")];
  out("B4.result", brief(await send(B, "Go on")));
});
showRows("B4", B.sessionId, before);

// ---------- E: automatic compaction in the middle of a turn ----------
const E = await makeApp("compact-e");
endPhase("E0.createApp");
await phase("E1.turn.first", async () => {
  script = [() => answer("Hello.")];
  out("E1.result", brief(await send(E, "Hi")));
});
before = msgCount(E.sessionId);
await phase("E2.turn.midturn", async () => {
  script = [
    () => calling({ inputTokens: 970_000, outputTokens: 5, totalTokens: 970_005 }, ["call_read_e", "Read", { file_path: `${dir}/a.txt` }]),
    (r) => {
      showRequest("E2.after", r);
      return answer("E2 done.");
    },
  ];
  out("E2.result", brief(await send(E, "Read a.txt and tell me")));
});
showRows("E2", E.sessionId, before);

// ---------- C: the endpoint answers context overflow (reactive) ----------
const C = await makeApp("compact-c");
endPhase("C0.createApp");
await phase("C1.turns", async () => {
  script = [() => answer("One.")];
  out("C1.result", brief(await send(C, "First")));
  script = [() => answer("Two.")];
  out("C1.result2", brief(await send(C, "Second")));
});
before = msgCount(C.sessionId);
await phase("C2.overflow", async () => {
  script = [
    () => {
      throw apiError(llamaMessage);
    },
    (r) => {
      showRequest("C2.retry", r);
      return answer("Three.");
    },
  ];
  out("C2.result", brief(await send(C, "Third")));
});
showRows("C2", C.sessionId, before);
await phase("C3.overflow.twice", async () => {
  script = [
    () => {
      throw apiError(llamaMessage);
    },
    () => {
      throw apiError(llamaMessage);
    },
  ];
  out("C3.result", brief(await send(C, "Fourth")));
});

// ---------- D: nothing to compact, failures, Escape ----------
const D = await makeApp("compact-d");
endPhase("D0.createApp");
await phase("D1.compact.empty", async () => {
  out("D1.result", brief(await D.submitPrompt("/compact" as never)), 900);
});
await phase("D2.turns", async () => {
  script = [() => answer("One.")];
  await send(D, "First");
  script = [() => answer("Two.")];
  await send(D, "Second");
});
before = msgCount(D.sessionId);
await phase("D3.compact.model.error", async () => {
  const fail = () => {
    throw new Error("summary endpoint down");
  };
  summaryScript = [fail, fail];
  out("D3.result", brief(await D.submitPrompt("/compact" as never)), 900);
});
showRows("D3", D.sessionId, before);
await phase("D4.compact.tool.call", async () => {
  const tool = () => calling(small, ["call_x", "Read", { file_path: `${dir}/a.txt` }]);
  summaryScript = [tool, tool];
  out("D4.result", brief(await D.submitPrompt("/compact" as never)), 900);
});
await phase("D5.compact.empty.summary", async () => {
  summaryScript = [() => answer("   "), () => answer("   ")];
  out("D5.result", brief(await D.submitPrompt("/compact" as never)), 900);
});
before = msgCount(D.sessionId);
await phase("D6.compact.escape", async () => {
  const controller = new AbortController();
  summaryScript = [
    (request) =>
      new Promise((_resolve, reject) => {
        const signal = request.abortSignal as AbortSignal | undefined;
        setTimeout(() => controller.abort(new Error("user escape")), 200);
        signal?.addEventListener("abort", () => reject(signal.reason ?? new Error("aborted")));
      }),
  ];
  out("D6.result", brief(await D.submitPrompt("/compact" as never, { abortSignal: controller.signal } as never)), 900);
});
showRows("D6", D.sessionId, before);
await phase("D7.compact.ok.then.again", async () => {
  summaryScript = [];
  out("D7.result", brief(await D.submitPrompt("/compact" as never)), 900);
  out("D7.again", brief(await D.submitPrompt("/compact" as never)), 900);
});
await phase("D8.turn.after", async () => {
  showNext = "D8";
  script = [() => answer("Still here.")];
  out("D8.result", brief(await send(D, "Are you there?")));
});
// ---------- F: todos and plan mode across a manual compaction ----------
const F = await makeApp("compact-f");
endPhase("F0.createApp");
await phase("F1.turn.todos", async () => {
  script = [
    () => calling(small, ["call_todo", "TodoWrite", { todos: [{ content: "step one", status: "in_progress", priority: "high" }] }]),
    () => answer("Tracked."),
  ];
  out("F1.result", brief(await send(F, "Track one step")));
  script = [() => answer("Ok.")];
  out("F1.result2", brief(await send(F, "Fine")));
  out("F1.mode", await F.setMode("plan" as never));
});
await phase("F2.compact", async () => {
  summaryScript = [];
  out("F2.result", brief(await F.submitPrompt("/compact" as never)), 900);
});
await phase("F3.turn.after", async () => {
  showNext = "F3";
  script = [() => answer("Planned.")];
  out("F3.result", brief(await send(F, "What is the plan?")));
});
console.log(`done\tids=${ids.size}`);
