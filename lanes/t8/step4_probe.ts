// Lane t8, step 4: the original's permission brokers (texts, types, lookup by tool call id).
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const B = await import(`${R}/core/src/permission/broker.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const request = (requestId: string, toolCallId: string, mode = "build") => ({
  input: {}, mode, reason: "r", requestId, requestedAt: new Date(0), riskLevel: "medium",
  ruleId: "x", sessionId: "s", toolCallId, toolName: "Bash", traceId: "t",
});
const failure = async (promise: Promise<unknown>) => {
  try {
    await promise;
    return null;
  } catch (error) {
    const e = error as { type?: string; message: string; context?: unknown };
    return { type: e.type, message: e.message, context: e.context };
  }
};

const deny = B.createDenyPermissionBroker();
const denied = await deny.requestPermission(request("p1", "c1"));
out("deny", { decision: denied.decision, reason: denied.reason, hasResolvedAt: denied.resolvedAt instanceof Date });
out("deny_guarded", await failure(deny.requestPermission(request("p1", "c1", "guarded"))));

const manual = B.createManualPermissionBroker();
const first = manual.requestPermission(request("p1", "c1"));
const second = manual.requestPermission(request("p2", "c2"));
out("duplicate", await failure(manual.requestPermission(request("p1", "c9"))));
out("list", manual.listPendingRequests().map((r: { requestId: string }) => r.requestId));
out("get_by_call", manual.getPendingRequest("c2")?.requestId ?? null);
out("resolve_by_call", manual.resolvePermission("c2", { decision: "allow", resolvedAt: new Date(5) }));
out("second", await second.then((r: { decision: string; resolvedAt: Date }) => ({ decision: r.decision, resolvedAt: r.resolvedAt.getTime() })));
out("resolve_missing", manual.resolvePermission("nope", { decision: "allow" }));
out("reject", manual.rejectPermission("p1", new Error("client gone")));
out("first", await failure(first));
out("timeout", await failure(manual.requestPermission(request("p3", "c3"), { timeoutMs: 1 })));
const controller = new AbortController();
const aborted = manual.requestPermission(request("p4", "c4"), { signal: controller.signal });
controller.abort();
out("abort", await failure(aborted));
out("list_end", manual.listPendingRequests());
