// Block B of lane t3: what the original ReadSessionContext answers where the screen can reach it
// (no saved sessions): its definition, the provider description composition of the registry,
// the refusals, the not-found and failed outputs, the model content of each status, and the
// session reference helpers. Pinned in crates/zc-core/src/tool/handlers/read_session_context.rs,
// session_context/{read_session_context,references,utils}.rs, tool/registry.rs.
// Run: ./x js lanes/t3/read_session_context_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const G = "/path/to/polybius-dev/ref/golden/req-001.json";
const H = await import(`${P}/core/src/tool/handlers/read-session-context.ts`);
const S = await import(`${P}/core/src/session-context/read-session-context.ts`);
const U = await import(`${P}/core/src/session-context/utils.ts`);
const { createToolRegistry } = await import(`${P}/core/src/tool/registry.ts`);
const fs = await import("node:fs");
const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));

const golden = JSON.parse(fs.readFileSync(G, "utf8")).body.tools.find((tool: { function: { name: string } }) => tool.function.name === "ReadSessionContext").function;
const registry = createToolRegistry();
registry.register(H.readSessionContextToolEntry);
const contract = registry.toContracts();
const offered = (Array.isArray(contract) ? contract : []).find((tool: { name: string }) => tool.name === "ReadSessionContext");
out("def ReadSessionContext", { description: offered?.description === golden.description, parameters: JSON.stringify(H.readSessionContextToolEntry.inputSchema) === JSON.stringify(golden.parameters), registryKeys: Object.keys(registry).concat(Object.getOwnPropertyNames(Object.getPrototypeOf(registry))) });
const { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes } = H.readSessionContextToolEntry.metadata;
out("meta", { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes, permission: H.readSessionContextToolEntry.permission, cancellation: H.readSessionContextToolEntry.cancellation });

const ctx = (extra: Record<string, unknown> = {}) => ({ toolCallId: "call_1", sessionId: "sess_current", traceId: "t", workspaceRoot: "/w", workingDirectory: "/w", abortSignal: new AbortController().signal, ...extra });
const attempt = async (f: () => Promise<unknown>) => { try { return { ok: await f() }; } catch (error) { return { error: (error as Error).message, type: (error as { type?: string }).type }; } };
const emptyStore = { getSession: async () => null, messages: async () => [] };
const failingStore = { getSession: async () => { throw new Error("database is locked"); }, messages: async () => [] };
for (const [label, input, extra] of [
  ["no store", { sessionId: "sess_abc", query: "q" }, {}],
  ["not found", { sessionId: "sess_abc", query: "what was decided" }, { sessionStore: emptyStore }],
  ["not found handoff", { sessionId: "sess_abc", query: "q", strategy: "handoff", maxTokens: 500 }, { sessionStore: emptyStore }],
  ["topic current not found", { sessionId: "current", query: "q", strategy: "topic" }, { sessionStore: emptyStore }],
  ["topic other session", { sessionId: "sess_abc", query: "q", strategy: "topic" }, { sessionStore: emptyStore }],
  ["store failure", { sessionId: "sess_abc", query: "q" }, { sessionStore: failingStore }],
] as const) {
  const result = await attempt(() => H.readSessionContextToolEntry.handler(input, ctx(extra)));
  out(`handler ${label}`, result);
  if ("ok" in result) out(`handler ${label} content`, H.readSessionContextToolEntry.formatModelContent(result.ok));
}
out("input current without topic", H.readSessionContextToolEntry.runtimeInputSchema.safeParse({ sessionId: "current", query: "q" }).error?.issues?.map((issue: { message: string }) => issue.message));
out("content success", S.formatReadSessionContextModelContent({ status: "success", sessionId: "sess_a", title: "Fix the build", strategy: "relevant", query: "q", source: "local", content: "BODY", messageCount: 3, selectedMessageCount: 2, truncated: true, nextCursor: 20 }));
out("content success plain", S.formatReadSessionContextModelContent({ status: "success", sessionId: "sess_a", strategy: "relevant", query: "q", source: "lite", content: "BODY", messageCount: 3, selectedMessageCount: 2, truncated: false }));
out("content failed no error", S.formatReadSessionContextModelContent({ status: "failed", sessionId: "sess_a", strategy: "relevant", query: "q", source: "none", content: "Failed.", messageCount: 0, selectedMessageCount: 0, truncated: false }));
out("budgets", [S.outputCharBudgetFromMaxTokens(undefined), S.outputCharBudgetFromMaxTokens(500), S.outputCharBudgetFromMaxTokens(3000), S.outputCharBudgetFromMaxTokens(20000), S.liteInputCharBudget(), S.maxLiteChunks()]);
out("references", [S.extractSessionReferences("see #sess_abc-1 and #sess_x.y_z, again #sess_abc-1, not #sess or sess_q"), S.buildReferencedSessionContextReminderBody("look at #sess_abc and #sess_def"), S.buildReferencedSessionContextReminderBody("none here")]);
out("utils", [U.truncateText("abcdef", 10), U.truncateText("abcdefghij".repeat(3), 10), U.truncateText("abcdefghij".repeat(3), 25), U.safeJson({ a: [1, "x"] }), U.safeJson(undefined)]);
